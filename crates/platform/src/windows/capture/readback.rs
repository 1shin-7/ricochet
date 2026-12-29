//! D3D11 copies and nonblocking maps run on the WGC dispatcher. The timer
//! is armed only for in-flight copies, including the last frame of a still window.
use super::{
    Error, Placement, Pool, Stream,
    queue::{Queue, SLOTS, Status, Ticket},
};
use std::{
    sync::{Arc, Mutex},
    thread::{self, ThreadId},
    time::Instant,
};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    System::{DispatcherQueue, DispatcherQueueTimer},
    Win32::Graphics::{
        Direct3D11::*,
        Dxgi::{
            Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC},
            DXGI_ERROR_WAS_STILL_DRAWING,
        },
    },
    core::IInspectable,
};
use windows_capture::frame::Frame;

pub(super) fn region(bounds: Placement, x: u32, y: u32, extent: (u32, u32)) -> Option<D3D11_BOX> {
    let right = x.checked_add(bounds.width)?;
    let bottom = y.checked_add(bounds.height)?;
    (right <= extent.0 && bottom <= extent.1).then_some(D3D11_BOX {
        left: x,
        top: y,
        front: 0,
        right,
        bottom,
        back: 1,
    })
}

pub(super) struct Readback {
    driver: Arc<Mutex<Driver>>,
    timer: DispatcherQueueTimer,
    token: i64,
}

impl Readback {
    pub(super) fn new(
        device: ID3D11Device,
        context: ID3D11DeviceContext,
        stream: Arc<Stream>,
    ) -> Result<Self, Error> {
        let driver = Arc::new(Mutex::new(Driver {
            owner: thread::current().id(),
            stream: stream.clone(),
            queue: Queue::new(),
            gpu: Gpu {
                device,
                context,
                textures: Default::default(),
            },
        }));
        let timer = DispatcherQueue::GetForCurrentThread()?.CreateTimer()?;
        timer.SetInterval(TimeSpan { Duration: 10_000 })?;
        timer.SetIsRepeating(true)?;
        let weak = Arc::downgrade(&driver);
        let token = timer.Tick(
            &TypedEventHandler::<DispatcherQueueTimer, IInspectable>::new(move |sender, _| {
                let Some(timer) = sender.as_ref() else {
                    return Ok(());
                };
                let Some(driver) = weak.upgrade() else {
                    return timer.Stop();
                };
                let result = driver
                    .lock()
                    .map_err(|_| Error::from(i18n::readback_queue_closed()))
                    .and_then(|mut driver| {
                        driver.poll()?;
                        Ok(driver.queue.idle())
                    });
                let idle = match result {
                    Ok(idle) => idle,
                    Err(error) => {
                        stream.finish(Some(i18n::capture_read_failed(error)));
                        true
                    }
                };
                if idle {
                    timer.Stop()?;
                }
                Ok(())
            }),
        )?;
        Ok(Self {
            driver,
            timer,
            token,
        })
    }

    pub(super) fn submit(
        &mut self,
        frame: &Frame<'_>,
        offset: (u32, u32),
        ticket: Ticket,
    ) -> Result<(), Error> {
        let mut driver = self.driver.lock().map_err(|_| i18n::readback_queue_closed())?;
        driver.poll()?;
        // SAFETY: this texture is borrowed only while the WGC frame is live.
        // Only the destination staging slot survives the callback.
        let source = unsafe { frame.as_raw_texture() };
        let Driver { gpu, queue, .. } = &mut *driver;
        queue.enqueue(ticket, |slot| {
            gpu.submit(slot, source, ticket.bounds, offset)
        })?;
        if !queue.idle() && !self.timer.IsRunning()? {
            self.timer.Start()?;
        }
        Ok(())
    }
}

impl Drop for Readback {
    fn drop(&mut self) {
        let _ = self.timer.Stop();
        let _ = self.timer.RemoveTick(self.token);
    }
}

struct Driver {
    owner: ThreadId,
    stream: Arc<Stream>,
    queue: Queue,
    gpu: Gpu,
}

impl Driver {
    fn poll(&mut self) -> Result<(), Error> {
        if self.owner != thread::current().id() {
            return Err(i18n::capture_thread_changed().into());
        }
        self.queue.poll(&self.stream, |slot, current| {
            self.gpu.read(slot, current, &self.stream.pool)
        })
    }
}

struct Texture {
    width: u32,
    height: u32,
    resource: ID3D11Texture2D,
}

struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    textures: [Option<Texture>; SLOTS],
}

struct Mapped<'a>(&'a ID3D11DeviceContext, &'a ID3D11Texture2D);
impl Drop for Mapped<'_> {
    fn drop(&mut self) {
        // SAFETY: constructed only after successful Map of subresource 0.
        unsafe { self.0.Unmap(self.1, 0) }
    }
}

impl Gpu {
    fn allocate(&mut self, slot: usize, width: u32, height: u32) -> Result<(), Error> {
        if self.textures[slot]
            .as_ref()
            .is_some_and(|t| t.width == width && t.height == height)
        {
            return Ok(());
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        };
        let mut texture = None;
        // SAFETY: description and output are live for the call. Map is read-only.
        unsafe {
            self.device
                .CreateTexture2D(&desc, None, Some(&mut texture))?;
        }
        self.textures[slot] = Some(Texture {
            width,
            height,
            resource: texture.ok_or(i18n::could_not_create_capture_texture())?,
        });
        Ok(())
    }
    fn submit(
        &mut self,
        slot: usize,
        src: &ID3D11Texture2D,
        bounds: Placement,
        (x, y): (u32, u32),
    ) -> Result<bool, Error> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: borrowed from the active capture callback.
        unsafe { src.GetDesc(&mut desc) };
        let Some(region) = region(bounds, x, y, (desc.Width, desc.Height)) else {
            return Ok(false);
        };
        if desc.Format != DXGI_FORMAT_R8G8B8A8_UNORM || desc.SampleDesc.Count != 1 {
            return Err(i18n::unsupported_texture_format().into());
        }
        self.allocate(slot, bounds.width, bounds.height)?;
        let dst = &self.textures[slot]
            .as_ref()
            .ok_or(i18n::could_not_create_capture_texture())?
            .resource;
        // SAFETY: checked dimensions and formats, no slot remains mapped.
        // This immediate context has no swap chain to drive submission.
        unsafe {
            self.context
                .CopySubresourceRegion(dst, 0, 0, 0, 0, src, 0, Some(&region));
            self.context.Flush();
        }
        Ok(true)
    }

    fn read(&self, slot: usize, current: bool, pool: &Pool) -> Result<Status, Error> {
        let texture = self.textures[slot].as_ref().ok_or(i18n::capture_texture_released())?;
        let dst = &texture.resource;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the queue owns this staging resource. No subsequent copy
        // may target this slot until the mapping has been released.
        let result = unsafe {
            self.context.Map(
                dst,
                0,
                D3D11_MAP_READ,
                D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32,
                Some(&mut mapped),
            )
        };
        match result {
            Ok(()) => {}
            Err(err) if err.code() == DXGI_ERROR_WAS_STILL_DRAWING => return Ok(Status::Busy),
            Err(err) => return Err(err.into()),
        }
        let at = Instant::now();
        let _guard = Mapped(&self.context, dst);
        if !current {
            return Ok(Status::Discarded);
        }
        let (width, height) = (texture.width, texture.height);
        let pitch = mapped.RowPitch as usize;
        let row = width as usize * 4;
        if mapped.pData.is_null()
            || pitch < row
            || pitch
                .checked_mul(height as usize)
                .is_none_or(|n| n > isize::MAX as usize)
        {
            return Err(i18n::invalid_texture_stride().into());
        }
        let pic = pool
            .copy(width, height, |y| {
                // SAFETY: y < height, row <= pitch. Borrow only the initialized
                // pixel bytes of each scanline, never the alignment padding.
                Some(unsafe {
                    std::slice::from_raw_parts(mapped.pData.cast::<u8>().add(y * pitch), row)
                })
            })
            .ok_or(i18n::could_not_copy_frame())?;
        Ok(Status::Ready { pic, mapped: at })
    }
}

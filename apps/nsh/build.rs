use roxmltree::{Document, Node};
use std::{env, error::Error, fs, path::PathBuf};
use tiny_skia::{Pixmap, Transform};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const ANDROID: &str = "http://schemas.android.com/apk/res/android";

fn resource(name: &str) -> Result<String> {
    let path = format!("../android/app/src/main/res/{name}.xml");
    println!("cargo:rerun-if-changed={path}");
    Ok(fs::read_to_string(path)?)
}

fn drawable<'a>(root: Node<'a, '_>, layer: &str) -> Result<&'a str> {
    root.children()
        .find(|n| n.has_tag_name(layer))
        .and_then(|n| n.attribute((ANDROID, "drawable")))
        .ok_or_else(|| format!("missing launcher {layer}").into())
}

// The adaptive icon's 108 dp canvas includes 18 dp of overscan on each side.
fn launcher() -> Result<String> {
    let xml = resource("mipmap-anydpi/ic_launcher")?;
    let root = Document::parse(&xml)?;
    let background = drawable(root.root_element(), "background")?
        .strip_prefix("@color/")
        .ok_or("expected a launcher color")?;
    let colors = resource("values/colors")?;
    let palette = Document::parse(&colors)?;
    let fill = palette
        .descendants()
        .find(|n| n.has_tag_name("color") && n.attribute("name") == Some(background))
        .and_then(|n| n.text())
        .ok_or("missing launcher surface")?;
    let vector = resource(
        drawable(root.root_element(), "foreground")?
            .strip_prefix('@')
            .ok_or("expected a drawable reference")?,
    )?;
    let foreground = Document::parse(&vector)?;
    let root = foreground.root_element();
    for dimension in ["viewportWidth", "viewportHeight"] {
        if root.attribute((ANDROID, dimension)) != Some("108") {
            return Err("expected a 108 dp adaptive icon viewport".into());
        }
    }
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="72" height="72" viewBox="18 18 72 72" fill="none"><rect x="18" y="18" width="72" height="72" rx="16" fill="{fill}"/>"#
    );
    for path in root.children().filter(Node::is_element) {
        if !path.has_tag_name("path") {
            return Err("unsupported launcher vector element".into());
        }
        svg.push_str("<path");
        for attr in path.attributes() {
            let key = match attr.name() {
                "pathData" => "d",
                "fillColor" => "fill",
                "strokeColor" => "stroke",
                "strokeWidth" => "stroke-width",
                "strokeLineCap" => "stroke-linecap",
                other => return Err(format!("unsupported launcher attribute {other}").into()),
            };
            svg.push_str(&format!(r#" {key}="{}""#, attr.value()));
        }
        svg.push_str("/>");
    }
    svg.push_str("</svg>");
    Ok(svg)
}

fn png(tree: &resvg::usvg::Tree, side: u32) -> Result<Vec<u8>> {
    let mut pixels = Pixmap::new(side, side).ok_or("invalid icon size")?;
    let scale = side as f32 / tree.size().width();
    resvg::render(
        tree,
        Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    Ok(pixels.encode_png()?)
}

#[cfg(windows)]
fn windows_icon(tree: &resvg::usvg::Tree, path: PathBuf) -> Result<()> {
    use image::{
        ExtendedColorType,
        codecs::ico::{IcoEncoder, IcoFrame},
    };
    let mut frames = Vec::new();
    for side in [16, 24, 32, 48, 64, 128, 256] {
        frames.push(IcoFrame::with_encoded(
            png(tree, side)?,
            side,
            side,
            ExtendedColorType::Rgba8,
        )?);
    }
    IcoEncoder::new(fs::File::create(&path)?).encode_images(&frames)?;
    winresource::WindowsResource::new()
        .set_icon(path.to_str().ok_or("non-Unicode icon path")?)
        .compile()?;
    Ok(())
}

fn main() -> Result<()> {
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("missing build directory")?);
    let svg = launcher()?;
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default())?;
    fs::write(out.join("launcher.svg"), svg)?;
    #[cfg(windows)]
    if env::var("CARGO_CFG_TARGET_OS")? == "windows" {
        windows_icon(&tree, out.join("Ricochet.ico"))?;
    }
    // Only one target writes the shared iconset during a universal build.
    println!("cargo:rerun-if-env-changed=RICOCHET_ICONSET");
    if let Some(dir) = env::var_os("RICOCHET_ICONSET")
        && env::var("CARGO_CFG_TARGET_ARCH")? == "aarch64"
    {
        let dir = PathBuf::from(dir);
        fs::create_dir_all(&dir)?;
        for size in [16, 32, 128, 256, 512] {
            for (suffix, factor) in [("", 1), ("@2x", 2)] {
                let name = format!("icon_{size}x{size}{suffix}.png");
                fs::write(dir.join(name), png(&tree, size * factor)?)?;
            }
        }
    }
    Ok(())
}

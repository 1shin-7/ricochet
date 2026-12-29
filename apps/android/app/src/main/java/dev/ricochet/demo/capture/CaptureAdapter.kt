package dev.ricochet.demo.capture

import android.content.Context
import dev.ricochet.session.EventRicochet
import dev.ricochet.demo.*
import dev.ricochet.demo.R
import dev.ricochet.demo.storage.*
import dev.ricochet.platform.capture.*
import kotlinx.coroutines.flow.update

internal class CaptureAdapter(
    private val context:Context, private val publish:(RenderData?,Options)->Unit
): CaptureHost<DumpWriter> {
    private val store=DumpStore(context)
    private val feature=EventRicochet
    override val format get()=with(Session.options.value){
        CaptureFormat(feature.analysisShortSide,dump,fps,mbps)
    }
    override fun writer(profile:Profile,fail:(String)->Unit):DumpWriter {
        val o=Session.options.value
        val version=context.packageManager.getPackageInfo(context.packageName,0).versionName.orEmpty()
        val spec=feature.descriptor
        return store.create(profile.toString(),o.toString(),version,o.reserveMb*1048576L,spec,fail)
    }
    override fun consumer(router:FrameRouter?,sink:DumpWriter?,encoder:VideoEncoder?)=
        FrameConsumer(router,sink,encoder,feature::open,publish)
    override fun changed(){Session.revision.update{it+1}}
    override fun configured(format:String,downgraded:Boolean,recording:Boolean){
        Session.state.update{it.copy(format=format,recordedUs=0,bytes=0,encodeHz=0.0,
            failure=if(downgraded)localized(R.string.recording_quality_reduced_to_fit_encoder) else if(recording)null else it.failure)}
    }
    override fun failure(reason:String){Session.state.update{it.copy(failure=reason)}}
    override fun disableRecording(reason:String){
        Session.save(context,Session.options.value.copy(dump=false))
        failure(reason)
    }
    override fun clear()=publish(null,Session.options.value)
}

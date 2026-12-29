package dev.ricochet.session

import dev.ricochet.analysis.EventSink
import dev.ricochet.demo.BuildConfig
import dev.ricochet.framework.Descriptor
import dev.ricochet.framework.FeatureId

object EventRicochet {
    val analysisShortSide=BuildConfig.ANALYSIS_WIDTH
    val descriptor by lazy {
        Descriptor(FeatureId("lastwar","event_ricochet"),"rust-session-1",
            Bridge.resourceDigest,analysisShortSide)
    }
    fun open(host:EventSink)=NativeSession(host,live=true)
}

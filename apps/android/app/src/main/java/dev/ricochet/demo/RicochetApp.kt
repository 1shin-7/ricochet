package dev.ricochet.demo

import android.app.Application
import android.content.res.Resources
import androidx.annotation.StringRes

// Services and worker callbacks can also produce messages before the first Activity.
private lateinit var strings: Resources

class RicochetApp : Application() {
    override fun onCreate() {
        super.onCreate()
        strings = resources
    }
}

internal fun localized(@StringRes id: Int): String = strings.getString(id)
internal fun localized(@StringRes id: Int, vararg args: Any): String = strings.getString(id, *args)

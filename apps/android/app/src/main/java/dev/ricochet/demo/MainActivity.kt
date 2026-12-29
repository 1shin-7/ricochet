package dev.ricochet.demo

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionConfig
import android.media.projection.MediaProjectionManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import dev.ricochet.demo.ui.Ricochet
import androidx.compose.runtime.*
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.*
import androidx.compose.ui.platform.LocalContext

class MainActivity : ComponentActivity() {
    private var permission by mutableStateOf(false)
    private val overlayRequest = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        permission = Settings.canDrawOverlays(this)
    }
    private val notificationRequest = registerForActivityResult(ActivityResultContracts.RequestPermission()) {
        requestCapture()
    }
    private val captureRequest = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val data = result.data
        if (result.resultCode == RESULT_OK && data != null) {
            val service = Intent(this, CaptureService::class.java)
                .putExtra("code", result.resultCode)
                .putExtra("data", data)
            startForegroundService(service)
            moveTaskToBack(true)
        } else {
            Session.state.value = LiveState(message = localized(R.string.screen_capture_canceled))
        }
    }

    private fun requestCapture() {
        val manager = getSystemService(MediaProjectionManager::class.java)
        val request = if (Build.VERSION.SDK_INT >= 34) {
            manager.createScreenCaptureIntent(MediaProjectionConfig.createConfigForUserChoice())
        } else {
            manager.createScreenCaptureIntent()
        }
        captureRequest.launch(request)
    }

    private fun startCapture() {
        when {
            !Settings.canDrawOverlays(this) -> overlayRequest.launch(
                Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName"))
            )
            Build.VERSION.SDK_INT >= 33 &&
                checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED ->
                notificationRequest.launch(Manifest.permission.POST_NOTIFICATIONS)
            else -> requestCapture()
        }
    }

    private fun saveOptions(next: Options) {
        val updateCapture = next.dump != Session.options.value.dump
        Session.save(this, next)
        if (updateCapture && Session.state.value.running) {
            startService(Intent(this, CaptureService::class.java).setAction("OPTIONS"))
        }
    }

    override fun onResume() {
        super.onResume()
        Session.dashboardVisible = true
        permission = Settings.canDrawOverlays(this)
    }

    override fun onPause() {
        Session.dashboardVisible = false
        super.onPause()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        Session.load(this)
        permission = Settings.canDrawOverlays(this)
        setContent {
            RicochetTheme {
                val options by Session.options.collectAsState()
                val live by Session.state.collectAsState()
                Ricochet(options, live, permission, ::saveOptions, ::startCapture) {
                    stopService(Intent(this, CaptureService::class.java))
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun RicochetTheme(content: @Composable () -> Unit) {
    val context = LocalContext.current
    val dark = isSystemInDarkTheme()
    val colors = when {
        Build.VERSION.SDK_INT >= 31 && dark -> dynamicDarkColorScheme(context)
        Build.VERSION.SDK_INT >= 31 -> dynamicLightColorScheme(context)
        dark -> darkColorScheme()
        else -> lightColorScheme()
    }
    MaterialExpressiveTheme(colorScheme = colors, motionScheme = MotionScheme.expressive(), content = content)
}

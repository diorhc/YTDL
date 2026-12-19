package com.ytdl.desktop

import android.app.Activity
import android.content.ContentValues
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.provider.Settings
import android.util.Log
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.yausername.ffmpeg.FFmpeg
import com.yausername.youtubedl_android.YoutubeDL
import com.yausername.youtubedl_android.YoutubeDLRequest
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Embedded yt-dlp for Android (no Termux): wraps youtubedl-android, which
 * ships Python + yt-dlp + ffmpeg inside the APK (GPL-3.0, see ANDROID_LICENSE.md).
 *
 * Rust calls these commands through `run_mobile_plugin_async`; download
 * progress lines stream back over a Tauri Channel so the shared Rust
 * progress tracker / error classifier work exactly like on desktop.
 */
@TauriPlugin
class YtdlPlugin(private val activity: Activity) : Plugin(activity) {
  private val tag = "YTDL-Plugin"
  // yt-dlp runs are blocking; never run them on the main thread.
  private val pool = Executors.newCachedThreadPool()
  private val initDone = CountDownLatch(1)
  private val initOk = AtomicBoolean(false)
  @Volatile private var initError: String? = null
  // Running downloads (id → percent) for the foreground service notification.
  private val active = ConcurrentHashMap<String, Int>()
  @Volatile private var lastNotify = 0L

  init {
    // Unpacking Python/yt-dlp takes a few seconds on first launch: start now.
    pool.execute {
      try {
        YoutubeDL.getInstance().init(activity.applicationContext)
        FFmpeg.getInstance().init(activity.applicationContext)
        initOk.set(true)
        Log.i(tag, "youtubedl-android ready, yt-dlp ${ytdlpVersion()}")
      } catch (e: Throwable) {
        initError = e.message ?: e.toString()
        Log.e(tag, "youtubedl-android init failed", e)
      } finally {
        initDone.countDown()
      }
    }
    SharedLinks.capture(activity.intent)
  }

  /** Wait for init (bounded) and report whether embedded yt-dlp works. */
  @Command
  fun status(invoke: Invoke) {
    pool.execute {
      initDone.await(90, java.util.concurrent.TimeUnit.SECONDS)
      val res = JSObject()
      res.put("ready", initOk.get())
      res.put("error", initError)
      if (initOk.get()) {
        res.put("version", ytdlpVersion())
      }
      invoke.resolve(res)
    }
  }

  @InvokeArg
  class RunArgs {
    lateinit var id: String
    lateinit var args: Array<String>
    var onLine: Channel? = null
  }

  /**
   * Run yt-dlp with the given arguments (URL included, last). Each stdout
   * line is sent to `onLine`; resolves with the full stdout when finished.
   * Rejects with code "CANCELLED" when stopped via [cancel].
   */
  @Command
  fun run(invoke: Invoke) {
    val args = invoke.parseArgs(RunArgs::class.java)
    // Real downloads (not -J metadata calls) keep the service running.
    val isDownload = args.args.contains("--newline")
    pool.execute {
      if (!awaitReady(invoke)) return@execute
      if (isDownload) {
        active[args.id] = 0
        refreshService(force = true)
      }
      try {
        val (options, url) = YtdlArgs.split(args.args.toList())
        // The library adds its own options (--ffmpeg-location) after ours but
        // before the links, so "--" must travel with the link.
        val request = YoutubeDLRequest(listOf("--", url))
        for ((flag, value) in options) {
          if (value == null) request.addOption(flag) else request.addOption(flag, value)
        }
        val response = YoutubeDL.getInstance().execute(request, args.id) { progress, _, line ->
          if (isDownload && progress >= 0) {
            active[args.id] = progress.toInt().coerceIn(0, 100)
            refreshService()
          }
          args.onLine?.let { ch ->
            val msg = JSObject()
            msg.put("line", line)
            ch.send(msg)
          }
        }
        val res = JSObject()
        res.put("out", response.out)
        res.put("err", response.err)
        res.put("exitCode", response.exitCode)
        invoke.resolve(res)
      } catch (e: YoutubeDL.CanceledException) {
        invoke.reject("Download cancelled", "CANCELLED")
      } catch (e: Throwable) {
        Log.w(tag, "yt-dlp run failed", e)
        invoke.reject(e.message ?: e.toString(), "FAILED")
      } finally {
        if (isDownload) {
          active.remove(args.id)
          refreshService(force = true)
        }
      }
    }
  }

  /** Update the foreground service: at most once a second unless forced. */
  private fun refreshService(force: Boolean = false) {
    val now = System.currentTimeMillis()
    if (!force && now - lastNotify < 1000) return
    lastNotify = now
    val values = active.values.toList()
    val percent = if (values.isEmpty()) -1 else values.sum() / values.size
    DownloadService.update(activity.applicationContext, values.size, percent)
  }

  @InvokeArg
  class PublishArgs {
    lateinit var path: String
    lateinit var root: String
  }

  /**
   * Move a finished download from the app's staging folder into
   * Download/YTDL/<same subfolder> through MediaStore: no "all files" access
   * needed, and galleries/players see the file right away. Resolves with the
   * final path (or the staging path if publishing failed).
   */
  @Command
  fun publish(invoke: Invoke) {
    val args = invoke.parseArgs(PublishArgs::class.java)
    pool.execute {
      val res = JSObject()
      res.put("path", try { publishFile(File(args.path), File(args.root)) } catch (e: Throwable) {
        Log.w(tag, "publish failed, keeping ${args.path}", e)
        args.path
      })
      invoke.resolve(res)
    }
  }

  private fun publishFile(src: File, root: File): String {
    val rel = src.parentFile?.relativeTo(root)?.path?.takeIf { it.isNotEmpty() && !it.startsWith("..") }
    val sub = listOfNotNull("YTDL", rel).joinToString("/")
    val downloads = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
      val dir = File(downloads, sub).apply { mkdirs() }
      var target = File(dir, src.name)
      var n = 2
      while (target.exists()) target = File(dir, "${src.nameWithoutExtension} ($n).${src.extension}").also { n++ }
      src.copyTo(target)
      src.delete()
      return target.absolutePath
    }
    val resolver = activity.contentResolver
    val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(src.extension.lowercase())
      ?: "application/octet-stream"
    val values = ContentValues().apply {
      put(MediaStore.MediaColumns.DISPLAY_NAME, src.name)
      put(MediaStore.MediaColumns.MIME_TYPE, mime)
      put(MediaStore.MediaColumns.RELATIVE_PATH, "${Environment.DIRECTORY_DOWNLOADS}/$sub")
      put(MediaStore.MediaColumns.IS_PENDING, 1)
    }
    val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
      ?: throw IllegalStateException("MediaStore insert failed")
    try {
      resolver.openOutputStream(uri)?.use { out -> src.inputStream().use { it.copyTo(out) } }
        ?: throw IllegalStateException("no output stream")
      values.clear()
      values.put(MediaStore.MediaColumns.IS_PENDING, 0)
      resolver.update(uri, values, null, null)
    } catch (e: Throwable) {
      resolver.delete(uri, null, null)
      throw e
    }
    // MediaStore renames on a name clash ("video (1).mp4"): read the real name.
    val name = resolver.query(uri, arrayOf(MediaStore.MediaColumns.DISPLAY_NAME), null, null, null)
      ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: src.name
    src.delete()
    return File(downloads, "$sub/$name").absolutePath
  }

  @InvokeArg
  class CancelArgs {
    lateinit var id: String
  }

  @Command
  fun cancel(invoke: Invoke) {
    val args = invoke.parseArgs(CancelArgs::class.java)
    val res = JSObject()
    res.put("stopped", YoutubeDL.getInstance().destroyProcessById(args.id))
    invoke.resolve(res)
  }

  /** Update the bundled yt-dlp (sites change often). */
  @Command
  fun update(invoke: Invoke) {
    pool.execute {
      if (!awaitReady(invoke)) return@execute
      try {
        cachedVersion = null
        val status = YoutubeDL.getInstance()
          .updateYoutubeDL(activity.applicationContext, YoutubeDL.UpdateChannel._STABLE)
        val res = JSObject()
        res.put("status", status?.name ?: "UNKNOWN")
        res.put("version", ytdlpVersion())
        invoke.resolve(res)
      } catch (e: Throwable) {
        invoke.reject(e.message ?: e.toString())
      }
    }
  }

  @InvokeArg
  class InstallArgs {
    lateinit var path: String
  }

  /**
   * Hand a downloaded and verified update to the system installer, which asks
   * the user to confirm. Until installs from YTDL are allowed (Android 8+),
   * open that settings page instead and resolve with "permission".
   */
  @Command
  fun installApk(invoke: Invoke) {
    val args = invoke.parseArgs(InstallArgs::class.java)
    val res = JSObject()
    try {
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && !activity.packageManager.canRequestPackageInstalls()) {
        activity.startActivity(
          Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${activity.packageName}"))
        )
        res.put("status", "permission")
      } else {
        val uri = FileProvider.getUriForFile(activity, "${activity.packageName}.fileprovider", File(args.path))
        activity.startActivity(
          Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, "application/vnd.android.package-archive")
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        )
        res.put("status", "installing")
      }
      invoke.resolve(res)
    } catch (e: Throwable) {
      Log.w(tag, "Could not open the installer", e)
      invoke.reject(e.message ?: e.toString())
    }
  }

  /** Text shared to YTDL from another app ("Share → YTDL"), consumed once. */
  @Command
  fun takeSharedText(invoke: Invoke) {
    val res = JSObject()
    res.put("text", SharedLinks.take())
    invoke.resolve(res)
  }

  override fun onNewIntent(intent: Intent) {
    SharedLinks.capture(intent)
  }

  /**
   * The library only records a version after its first self-update, so ask
   * the bundled yt-dlp directly when it has none (cached per process).
   */
  @Volatile private var cachedVersion: String? = null
  private fun ytdlpVersion(): String? {
    YoutubeDL.getInstance().version(activity.applicationContext)?.let { return it }
    cachedVersion?.let { return it }
    return try {
      val out = YoutubeDL.getInstance().execute(YoutubeDLRequest(emptyList()).apply { addOption("--version") }).out.trim()
      out.takeIf { it.isNotEmpty() }?.also { cachedVersion = it }
    } catch (e: Throwable) {
      Log.w(tag, "Could not read yt-dlp version", e)
      null
    }
  }

  private fun awaitReady(invoke: Invoke): Boolean {
    initDone.await(90, java.util.concurrent.TimeUnit.SECONDS)
    if (!initOk.get()) {
      invoke.reject("Embedded yt-dlp is not available: ${initError ?: "initialization timed out"}", "NOT_READY")
      return false
    }
    return true
  }
}

/** Splits a yt-dlp command line into options and its link. */
object YtdlArgs {
  /**
   * The link is always the last argument. Nothing else is taken for one: an
   * option's value can be an http address too (`--proxy http://…`).
   * A "--" separator is dropped; the caller puts it right before the link.
   */
  fun split(args: List<String>): Pair<List<Pair<String, String?>>, String> {
    val url = args.last()
    require(url.startsWith("http://") || url.startsWith("https://")) { "Not a link: $url" }
    val opts = args.dropLast(1).filter { it != "--" }
    val options = mutableListOf<Pair<String, String?>>()
    var i = 0
    while (i < opts.size) {
      val value = opts.getOrNull(i + 1)?.takeIf { !it.startsWith("-") }
      options.add(opts[i] to value)
      i += if (value == null) 1 else 2
    }
    return options to url
  }
}

/** Holds a link shared via ACTION_SEND until the web UI picks it up. */
object SharedLinks {
  @Volatile private var pending: String? = null

  fun capture(intent: Intent?) {
    if (intent?.action != Intent.ACTION_SEND || intent.type?.startsWith("text/") != true) return
    val text = intent.getStringExtra(Intent.EXTRA_TEXT) ?: return
    // Apps often share "Title https://…": keep only the first link.
    val url = Regex("https?://\\S+").find(text)?.value ?: return
    pending = url
  }

  fun take(): String? {
    val value = pending
    pending = null
    return value
  }
}

package com.ytdl.desktop

import com.yausername.youtubedl_android.YoutubeDLRequest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class YtdlArgsTest {
  private val link = "https://www.instagram.com/reel/x/"

  /** The final command line, with the option youtubedl-android adds itself. */
  private fun command(vararg args: String): List<String> {
    val (options, url) = YtdlArgs.split(args.toList())
    val request = YoutubeDLRequest(listOf("--", url))
    for ((flag, value) in options) {
      if (value == null) request.addOption(flag) else request.addOption(flag, value)
    }
    request.addOption("--ffmpeg-location", "/lib/libffmpeg.so")
    return request.buildCommand()
  }

  /** 3.3.0 sent "--" as an option: yt-dlp then never saw --ffmpeg-location. */
  @Test
  fun ffmpegLocationStaysBeforeTheSeparator() {
    for (cmd in listOf(command("--newline", link), command("--newline", "--", link))) {
      assertEquals(listOf("--newline", "--ffmpeg-location", "/lib/libffmpeg.so", "--", link), cmd)
    }
  }

  @Test
  fun httpProxyIsNotALink() {
    val cmd = command("--proxy", "http://127.0.0.1:8080", "--newline", link)
    assertTrue(cmd.windowed(2).contains(listOf("--proxy", "http://127.0.0.1:8080")))
    assertEquals(listOf("--", link), cmd.takeLast(2))
  }

  @Test
  fun onlyWebLinksAreAccepted() {
    assertThrows(IllegalArgumentException::class.java) { YtdlArgs.split(listOf("--newline", "--exec")) }
  }
}

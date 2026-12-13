// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

package app.concat.editor.engine

import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/**
 * The AI link in a build without the engine: the settings screen still
 * shows, the switch still remembers what it was set to, and nothing
 * connects, because there is no API for an AI to reach.
 */
class NoAiLink(context: Context) : AiLinkBridge {
    override val defaultWorker = "https://concat-relay.mekohamada5.workers.dev"

    private val _status = MutableStateFlow(AiLinkStatus())
    override val status: StateFlow<AiLinkStatus> = _status

    override val prefs = AiLinkPrefs(context)

    override fun enable(worker: String, token: String) {
        prefs.worker = worker
        prefs.token = token
        prefs.on = true
        _status.value = AiLinkStatus(running = true)
    }

    override fun disable() {
        prefs.on = false
        _status.value = AiLinkStatus()
    }

    override fun newToken(): String = ""

    override fun mcpUrl(worker: String, token: String): String =
        "${worker.trimEnd('/').replaceFirst("wss://", "https://")}/v1/mcp/$token"

    override fun socketUrl(worker: String, token: String): String =
        "${worker.trimEnd('/').replaceFirst("https://", "wss://").replaceFirst("http://", "ws://")}/app?token=$token"

    override fun qrRows(worker: String, token: String): List<String> = emptyList()

    override fun restore() {
        if (prefs.on && prefs.token.isNotEmpty()) {
            _status.value = AiLinkStatus(running = true)
        }
    }
}

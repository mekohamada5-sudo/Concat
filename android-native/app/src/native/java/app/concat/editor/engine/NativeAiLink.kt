// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

package app.concat.editor.engine

import android.content.Context
import android.util.Log
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import uniffi.concat_mobile.AiLink
import uniffi.concat_mobile.EditorApi
import uniffi.concat_mobile.RelayEvents
import uniffi.concat_mobile.RelayStatus

/**
 * The AI link over the engine's own API: the socket lives in Rust
 * (`concat-relay`), and every tool an AI calls lands in the project that is
 * open on the screen, through the same API the screens call.
 *
 * Compiled only when the UniFFI bindings exist, the way the engine itself
 * is; the app above it holds the [AiLinkBridge] interface.
 */
@Suppress("unused") // Made by NativeEngineBridge, which EngineFactory finds by name.
class NativeAiLink(context: Context, api: EditorApi) : AiLinkBridge {
    override val defaultWorker = "https://concat-relay.mekohamada5.workers.dev"

    override val prefs = AiLinkPrefs(context)

    private val _status = MutableStateFlow(AiLinkStatus())
    override val status: StateFlow<AiLinkStatus> = _status

    private val link: AiLink = AiLink(
        api,
        object : RelayEvents {
            // On the link's own thread, which is why this is a flow and not a
            // Compose state: the screen reads it on the main thread.
            override fun changed(status: RelayStatus) {
                _status.value = AiLinkStatus(
                    running = status.running,
                    connected = status.connected,
                    attempts = status.attempts,
                    lastError = status.lastError,
                )
            }
        },
    )

    override fun enable(worker: String, token: String) {
        prefs.worker = worker
        prefs.token = token
        prefs.on = true
        try {
            link.start(worker, token)
        } catch (error: Exception) {
            Log.w(TAG, "the link did not start: ${error.message}")
            _status.value = AiLinkStatus(running = false, lastError = error.message ?: "")
        }
    }

    override fun disable() {
        prefs.on = false
        try {
            link.stop()
        } catch (error: Exception) {
            Log.w(TAG, "the link did not stop: ${error.message}")
        }
        _status.value = AiLinkStatus()
    }

    override fun newToken(): String = try {
        link.mint()
    } catch (error: Exception) {
        Log.w(TAG, "a token was not minted: ${error.message}")
        ""
    }

    override fun mcpUrl(worker: String, token: String): String = try {
        link.mcpUrl(worker, token)
    } catch (error: Exception) {
        Log.w(TAG, "the connector's address did not read: ${error.message}")
        ""
    }

    override fun socketUrl(worker: String, token: String): String = try {
        link.socketUrl(worker, token)
    } catch (error: Exception) {
        Log.w(TAG, "the link's address did not read: ${error.message}")
        ""
    }

    override fun qrRows(worker: String, token: String): List<String> = try {
        link.qrRows(worker, token)
    } catch (error: Exception) {
        Log.w(TAG, "the link did not draw as a code: ${error.message}")
        emptyList()
    }

    override fun restore() {
        val saved = link.status()
        _status.value = AiLinkStatus(saved.running, saved.connected, saved.attempts, saved.lastError)
        if (prefs.on && prefs.token.isNotEmpty()) {
            enable(prefs.worker.ifEmpty { defaultWorker }, prefs.token)
        }
    }

    private companion object {
        const val TAG = "concat"
    }
}

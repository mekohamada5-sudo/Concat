// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

package app.concat.editor.engine

import android.content.Context
import kotlinx.coroutines.flow.StateFlow

/**
 * Where the AI link stands, as the settings screen shows it.
 *
 * @property running the person turned it on and the app is keeping it open.
 * @property connected the relay holds this app's socket: an AI can reach it now.
 * @property attempts how many times the socket has been opened since it was turned on.
 * @property lastError the last failure, in words for the screen; empty once connected.
 */
data class AiLinkStatus(
    val running: Boolean = false,
    val connected: Boolean = false,
    val attempts: Long = 0,
    val lastError: String = "",
)

/**
 * The AI link: one outbound socket to the relay, carrying the Model Context
 * Protocol to the engine's own API, so an AI edits the project that is open
 * on the screen.
 *
 * Two implementations: the native one over the engine, and [NoAiLink] for a
 * build without the library. The link belongs to the process, not to the
 * settings screen: closing the screen leaves it on.
 */
interface AiLinkBridge {
    /** The link as it changes: connected, dropped, refused. */
    val status: StateFlow<AiLinkStatus>

    /** The relay this build ships against, until the person types another. */
    val defaultWorker: String

    /** The link the person made, kept in the app's preferences. */
    val prefs: AiLinkPrefs

    /** Turns the link on with this address and token, and remembers both. */
    fun enable(worker: String, token: String)

    /** Turns the link off, and remembers that it was turned off. */
    fun disable()

    /** A fresh token, which replaces the old one: a new link. */
    fun newToken(): String

    /** The address an AI's connector is given, and the QR code holds: the
     *  relay's https MCP endpoint, with the token in its path. */
    fun mcpUrl(worker: String, token: String): String

    /** The app's own socket address. Internal: the screen does not show it. */
    fun socketUrl(worker: String, token: String): String

    /** The link as a QR code: rows of "0" and "1", top row first, "1" dark. */
    fun qrRows(worker: String, token: String): List<String>

    /** After a restart: the link the person left on, on again. */
    fun restore()
}

/**
 * The link in the app's preferences: the relay's address, the token, and
 * whether it was on when the app last closed. A token is minted the first
 * time the screen asks, so a person who never turned the link on has none.
 */
class AiLinkPrefs(context: Context) {
    private val store = context.getSharedPreferences("ai-link", Context.MODE_PRIVATE)

    /** The relay's address, empty until the screen fills it in. */
    var worker: String
        get() = store.getString("worker", null) ?: ""
        set(value) = store.edit().putString("worker", value).apply()

    /** The link token, empty until one is minted. */
    var token: String
        get() = store.getString("token", null) ?: ""
        set(value) = store.edit().putString("token", value).apply()

    /** Whether the link was on: what a restart turns back on. */
    var on: Boolean
        get() = store.getBoolean("on", false)
        set(value) = store.edit().putBoolean("on", value).apply()
}

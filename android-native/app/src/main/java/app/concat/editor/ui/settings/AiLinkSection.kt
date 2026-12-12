// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

package app.concat.editor.ui.settings

import android.content.ClipData
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.concat.editor.R
import app.concat.editor.engine.AiLinkBridge
import app.concat.editor.ui.Palette

/**
 * The AI link: one switch, the address an AI's connector is given, and the
 * same address as a QR code, which is how it gets to an AI on another phone
 * or a desktop without typing 43 characters.
 *
 * The link is the app's, not the screen's: the switch turns the socket on for
 * the whole app, and the socket outlives this screen.
 */
@Composable
fun AiLinkSection(link: AiLinkBridge) {
    val status by link.status.collectAsStateWithLifecycle()
    val prefs = link.prefs
    val context = LocalContext.current
    var worker by remember { mutableStateOf(prefs.worker.ifEmpty { link.defaultWorker }) }
    var token by remember { mutableStateOf(prefs.token) }
    var url by remember { mutableStateOf("") }
    var rows by remember { mutableStateOf<List<String>>(emptyList()) }
    var copied by remember { mutableStateOf(false) }

    // A link the first time, so the code can be scanned before it is on.
    LaunchedEffect(Unit) {
        if (token.isEmpty()) {
            val minted = link.newToken()
            if (minted.isNotEmpty()) {
                token = minted
                prefs.token = minted
            }
        }
    }
    LaunchedEffect(token, worker) {
        if (token.isNotEmpty()) {
            url = link.socketUrl(worker, token)
            url = link.mcpUrl(worker, token)

            rows = link.qrRows(worker, token)
        }
    }

    Column(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(Palette.surface).padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(stringResource(R.string.aiLink_title), color = Palette.text, fontSize = 14.sp)
                Text(
                    when {
                        !status.running -> stringResource(R.string.aiLink_off)
                        status.connected -> stringResource(R.string.aiLink_connected)
                        status.lastError.isNotEmpty() -> status.lastError
                        else -> stringResource(R.string.aiLink_waiting)
                    },
                    color = if (status.connected) Palette.accent else Palette.muted,
                    fontSize = 12.sp,
                )
            }
            Switch(
                checked = status.running,
                onCheckedChange = { want ->
                    if (want) link.enable(worker, token) else link.disable()
                },
            )
        }
        if (url.isNotEmpty()) {
            Text(
                url,
                color = Palette.muted,
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
            )
            Row(verticalAlignment = Alignment.CenterVertically) {
                TextButton(onClick = {
                    context.getSystemService(android.content.ClipboardManager::class.java)
                        .setPrimaryClip(ClipData.newPlainText("Concat", url))
                    copied = true
                }) {
                    Text(stringResource(if (copied) R.string.phoneSettings_copied else R.string.aiLink_copyLink))
                }
                TextButton(onClick = {
                    val minted = link.newToken()
                    if (minted.isNotEmpty()) {
                        token = minted
                        prefs.token = minted
                        copied = false
                        if (status.running) link.enable(worker, minted)
                    }
                }) {
                    Text(stringResource(R.string.aiLink_newLink))
                }
            }
        }
        if (rows.isNotEmpty()) {
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                QrCode(rows, Modifier.size(180.dp))
            }
        }
    }
}

/** The matrix as squares, on white: a QR code has to read at any theme. */
@Composable
private fun QrCode(rows: List<String>, modifier: Modifier = Modifier) {
    val width = rows.firstOrNull()?.length ?: return
    Canvas(modifier.background(Color.White)) {
        val cell = size.minDimension / width
        for (y in rows.indices) {
            val row = rows[y]
            for (x in row.indices) {
                if (row[x] == '1') {
                    drawRect(
                        color = Color.Black,
                        topLeft = Offset(x * cell, y * cell),
                        size = Size(cell, cell),
                    )
                }
            }
        }
    }
}

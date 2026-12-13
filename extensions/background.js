const WS_URL = "ws://127.0.0.1:9001";
let socket = null;
let reconnectTimer = null;

// Garde le service worker actif tant qu'une session est ouverte
chrome.alarms.create("keepAlive", { periodInMinutes: 0.4 });
chrome.alarms.onAlarm.addListener((alarm) => {
    if (alarm.name === "keepAlive" && (!socket || socket.readyState === WebSocket.CLOSED)) {
        connectToTerminal();
    }
});

function scheduleReconnect() {
    if (reconnectTimer) return;
    reconnectTimer = setTimeout(() => {
        reconnectTimer = null;
        connectToTerminal();
    }, 2000);
}

function sendJson(payload) {
    if (socket && socket.readyState === WebSocket.OPEN) {
        socket.send(JSON.stringify(payload));
    }
}

async function findGeminiTab() {
    const activeTabs = await chrome.tabs.query({
        active: true,
        url: "https://gemini.google.com/*"
    });
    if (activeTabs.length > 0) return activeTabs[0];

    const allGeminiTabs = await chrome.tabs.query({
        url: "https://gemini.google.com/*"
    });
    return allGeminiTabs.length > 0 ? allGeminiTabs[allGeminiTabs.length - 1] : null;
}

function connectToTerminal() {
    if (socket && (socket.readyState === WebSocket.OPEN || socket.readyState === WebSocket.CONNECTING)) {
        return;
    }

    try {
        socket = new WebSocket(WS_URL);
    } catch (err) {
        scheduleReconnect();
        return;
    }

    socket.onopen = () => {
        console.log("[omni-agent] Connecté au terminal sur", WS_URL);
        sendJson({ type: "hello", browser: "chromium", ai: "gemini" });
    };

    socket.onmessage = async (event) => {
        let msg;
        try {
            msg = JSON.parse(event.data);
        } catch {
            sendJson({ type: "error", message: "JSON invalide reçu depuis le terminal" });
            return;
        }

        if (msg.type === "ping") {
            sendJson({ type: "pong" });
            return;
        }

        if (msg.type === "prompt") {
            try {
                const tab = await findGeminiTab();
                if (!tab || !tab.id) {
                    sendJson({
                        type: "error",
                        id: msg.id ?? null,
                        message: "Aucun onglet gemini.google.com ouvert dans Chromium."
                    });
                    return;
                }

                const response = await chrome.tabs.sendMessage(tab.id, {
                    type: "EXECUTE_PROMPT",
                    id: msg.id ?? null,
                    text: msg.text
                });

                sendJson(response);
            } catch (err) {
                sendJson({
                    type: "error",
                    id: msg.id ?? null,
                    message: `Échec de communication avec l'onglet Gemini : ${err.message}`
                });
            }
        }
    };

    socket.onerror = () => {
        // Le traitement de fermeture est géré par onclose
    };

    socket.onclose = () => {
        socket = null;
        scheduleReconnect();
    };
}

connectToTerminal();
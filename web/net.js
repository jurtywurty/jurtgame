// jurtgame's online play in the browser: the game's connection is the page's own WebSocket.
// Messages that arrive wait here until the game takes them (once a frame); what the game
// sends before the connection is open waits to be sent. See src/conn.rs.
"use strict";

let jurtWs = null;
// Counts connections, so that a late event of an old one is ignored.
let jurtWsId = 0;
// 0 connecting, 1 open, 2 over.
let jurtWsState = 2;
let jurtWsOpened = false;
let jurtWsIn = [];
let jurtWsOut = [];
let jurtWsError = "";

function jurtWsText(ptr, len) {
    return new TextDecoder().decode(new Uint8Array(wasm_memory.buffer, ptr, len));
}

function jurtWsWrite(text, out, cap) {
    const bytes = new TextEncoder().encode(text).subarray(0, cap);
    new Uint8Array(wasm_memory.buffer, out, bytes.length).set(bytes);
    return bytes.length;
}

function jurtWsEnd(id, reason) {
    if (id === jurtWsId) {
        jurtWsState = 2;
        jurtWsError = reason;
    }
}

miniquad_add_plugin({
    register_plugin: function (importObject) {
        importObject.env.jurt_ws_open = function (ptr, len) {
            const url = jurtWsText(ptr, len);
            if (jurtWs) {
                jurtWs.close();
            }
            const id = ++jurtWsId;
            jurtWsState = 0;
            jurtWsOpened = false;
            jurtWsIn = [];
            jurtWsOut = [];
            jurtWsError = "";
            let ws;
            try {
                ws = new WebSocket(url);
            } catch (e) {
                jurtWs = null;
                jurtWsEnd(id, "that is not an address a browser can connect to");
                return;
            }
            jurtWs = ws;
            ws.binaryType = "arraybuffer";
            ws.onopen = () => {
                if (id !== jurtWsId) {
                    return;
                }
                jurtWsState = 1;
                jurtWsOpened = true;
                for (const m of jurtWsOut) {
                    ws.send(m);
                }
                jurtWsOut = [];
            };
            ws.onmessage = (ev) => {
                if (id === jurtWsId && ev.data instanceof ArrayBuffer) {
                    jurtWsIn.push(new Uint8Array(ev.data));
                }
            };
            ws.onclose = () => {
                if (jurtWsOpened) {
                    jurtWsEnd(id, "the connection was closed");
                } else if (location.protocol === "https:" && url.startsWith("ws:")) {
                    jurtWsEnd(id, "a page on https can only join servers over wss");
                } else {
                    jurtWsEnd(id, "could not connect to the server");
                }
            };
        };
        importObject.env.jurt_ws_state = function () {
            return jurtWsState;
        };
        importObject.env.jurt_ws_send = function (ptr, len) {
            const bytes = new Uint8Array(wasm_memory.buffer, ptr, len).slice();
            if (jurtWsState === 1) {
                jurtWs.send(bytes);
            } else if (jurtWsState === 0) {
                jurtWsOut.push(bytes);
            }
        };
        importObject.env.jurt_ws_next = function () {
            return jurtWsIn.length ? jurtWsIn[0].length : -1;
        };
        importObject.env.jurt_ws_take = function (out) {
            const m = jurtWsIn.shift();
            new Uint8Array(wasm_memory.buffer, out, m.length).set(m);
        };
        importObject.env.jurt_ws_close = function () {
            jurtWsId++;
            jurtWsState = 2;
            if (jurtWs) {
                jurtWs.close();
                jurtWs = null;
            }
        };
        importObject.env.jurt_ws_error = function (out, cap) {
            return jurtWsWrite(jurtWsError || "the connection was closed", out, cap);
        };
        // "host:port" when the server itself served this page (it marks it), else nothing.
        importObject.env.jurt_ws_server_page = function (out, cap) {
            const marked = document.querySelector('meta[name="jurtgame-server"]');
            return marked ? jurtWsWrite(location.host, out, cap) : 0;
        };
        importObject.env.jurt_ws_origin = function (out, cap) {
            return jurtWsWrite(location.protocol + "//" + location.host, out, cap);
        };
    },
    name: "jurtgame_net",
    version: 1,
});

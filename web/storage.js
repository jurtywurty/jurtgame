// jurtgame's files in the browser: worlds and settings live in IndexedDB. They are all read
// into memory before the game starts, so the game can read them at once; writes update the
// memory copy straight away and reach IndexedDB in the background.
"use strict";

const jurtFiles = new Map();
let jurtDb = null;
// A world file chosen in the import picker, until the game takes it.
let jurtPicked = null;

function jurtOpenStorage() {
    return new Promise((resolve) => {
        if (!window.indexedDB) {
            resolve();
            return;
        }
        const open = indexedDB.open("jurtgame", 1);
        open.onupgradeneeded = () => open.result.createObjectStore("files");
        open.onerror = () => {
            console.warn("jurtgame: no IndexedDB, nothing will be kept", open.error);
            resolve();
        };
        open.onsuccess = () => {
            jurtDb = open.result;
            const store = jurtDb.transaction("files", "readonly").objectStore("files");
            const cursor = store.openCursor();
            cursor.onsuccess = () => {
                const c = cursor.result;
                if (c) {
                    jurtFiles.set(c.key, new Uint8Array(c.value));
                    c.continue();
                } else {
                    resolve();
                }
            };
            cursor.onerror = () => resolve();
        };
    });
}

function jurtWarn(text) {
    const note = document.getElementById("note");
    if (note) {
        note.textContent = text;
        note.style.display = "block";
    }
}

function jurtName(ptr, len) {
    return new TextDecoder().decode(new Uint8Array(wasm_memory.buffer, ptr, len));
}

miniquad_add_plugin({
    register_plugin: function (importObject) {
        importObject.env.jurt_file_len = function (ptr, len) {
            const f = jurtFiles.get(jurtName(ptr, len));
            return f === undefined ? -1 : f.length;
        };
        importObject.env.jurt_file_read = function (ptr, len, out, outLen) {
            const f = jurtFiles.get(jurtName(ptr, len));
            if (f !== undefined) {
                new Uint8Array(wasm_memory.buffer, out, outLen).set(f.subarray(0, outLen));
            }
        };
        importObject.env.jurt_file_write = function (ptr, len, data, dataLen) {
            const name = jurtName(ptr, len);
            const bytes = new Uint8Array(wasm_memory.buffer, data, dataLen).slice();
            jurtFiles.set(name, bytes);
            if (!jurtDb) {
                return 1;
            }
            try {
                const tx = jurtDb.transaction("files", "readwrite");
                tx.objectStore("files").put(bytes, name);
                tx.onerror = () => jurtWarn("Your browser would not store " + name + " (" + tx.error + "). It may be out of space.");
            } catch (e) {
                jurtWarn("Your browser would not store " + name + " (" + e + ").");
                return 1;
            }
            return 0;
        };
        importObject.env.jurt_file_remove = function (ptr, len) {
            const name = jurtName(ptr, len);
            jurtFiles.delete(name);
            if (jurtDb) {
                jurtDb.transaction("files", "readwrite").objectStore("files").delete(name);
            }
        };
        importObject.env.jurt_download = function (ptr, len, data, dataLen) {
            const bytes = new Uint8Array(wasm_memory.buffer, data, dataLen).slice();
            const url = URL.createObjectURL(new Blob([bytes], { type: "application/octet-stream" }));
            const a = document.createElement("a");
            a.href = url;
            a.download = jurtName(ptr, len);
            document.body.appendChild(a);
            a.click();
            a.remove();
            setTimeout(() => URL.revokeObjectURL(url), 10000);
        };
        importObject.env.jurt_pick_file = function () {
            const input = document.createElement("input");
            input.type = "file";
            input.accept = ".vgame,.vgs,.png";
            input.onchange = () => {
                const f = input.files && input.files[0];
                if (f) {
                    f.arrayBuffer().then((b) => (jurtPicked = new Uint8Array(b)));
                }
            };
            input.click();
        };
        importObject.env.jurt_picked_len = function () {
            return jurtPicked === null ? -1 : jurtPicked.length;
        };
        importObject.env.jurt_picked_read = function (out, outLen) {
            new Uint8Array(wasm_memory.buffer, out, outLen).set(jurtPicked.subarray(0, outLen));
            jurtPicked = null;
        };
        importObject.env.jurt_pointer_locked = function () {
            return document.pointerLockElement === canvas ? 1 : 0;
        };
    },
    name: "jurtgame_storage",
    version: 1,
});

import assert from "node:assert/strict";
import test from "node:test";
import { createServer } from "vite";

async function loadStore(t) {
  const server = await createServer({
    configFile: false,
    server: { middlewareMode: true, watch: null, hmr: false },
    optimizeDeps: { noDiscovery: true },
  });
  t.after(async () => {
    delete globalThis.window;
    await server.close();
  });
  const { useAgentStore: store } = await server.ssrLoadModule("/src/store/agentStore.ts");
  return store;
}

test("store preserves newer events across pending IPC calls", async (t) => {
  const store = await loadStore(t);
  const initial = store.getState();
  let busy = true;
  globalThis.window = {
    __TAURI_INTERNALS__: {
      async invoke(command) {
        if (command === "get_agent_status") return initial.status;
        if (command === "get_settings") return initial.settings;
        if (command === "list_provider_presets") return [{ id: "test" }];
        assert.equal(command, "reset_agent_history");
        if (busy) throw new Error("Task running");
      },
    },
  };
  const loading = initial.hydrate();
  const status = { ...initial.status, phase: "acting" };
  const settings = { ...initial.settings, speed_percent: 130 };
  initial.setStatus(status);
  initial.setSettings(settings);
  await loading;
  assert.equal(store.getState().status, status);
  assert.equal(store.getState().settings, settings);
  assert.equal(store.getState().presets[0].id, "test");

  initial.addStep({ step: 1 });
  await assert.rejects(initial.clearSteps(), /Task running/);
  assert.deepEqual(store.getState().steps, [{ step: 1 }]);
  busy = false;
  const clearing = initial.clearSteps();
  initial.addStep({ step: 2 });
  await clearing;
  assert.deepEqual(store.getState().steps, [{ step: 2 }]);
});

test("voice events publish each completed dictation once", async (t) => {
  const store = await loadStore(t);
  const initial = store.getState();
  const listeners = new Map();
  globalThis.window = {
    __TAURI_INTERNALS__: {
      transformCallback: (callback) => callback,
      async invoke(command, args) {
        if (command === "plugin:event|listen") {
          listeners.set(args.event, args.handler);
          return listeners.size;
        }
        if (command === "get_agent_status") return initial.status;
        if (command === "get_settings") return initial.settings;
        if (command === "list_provider_presets") return [];
        assert.fail(command);
      },
    },
  };
  const errors = [];
  initial.initListeners((message) => errors.push(message));
  listeners.get("voice:error")({ payload: "Microphone unavailable" });
  assert.deepEqual(errors, ["Microphone unavailable"]);
  const sendVoice = (state, transcript = null) => {
    listeners.get("voice:state")({ payload: { state, transcript, level: 0 } });
  };
  for (const expectedSeq of [1, 2]) {
    sendVoice("recording");
    sendVoice("transcribing");
    sendVoice("idle", "Open notes");
    sendVoice("idle", "Open notes");
    assert.equal(store.getState().voiceTranscriptSeq, expectedSeq);
    assert.equal(store.getState().voice.transcript, "Open notes");
  }
  sendVoice("transcribing");
  sendVoice("idle", " ");
  assert.equal(store.getState().voiceTranscriptSeq, 2);
});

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

  // Verify optional 7-band Hz spectrum payloads are preserved alongside legacy payloads.
  const bands = [0.85, 0.62, 0.44, 0.71, 0.53, 0.28, 0.14];
  listeners.get("voice:state")({ payload: { state: "recording", level: 0.42, bands, transcript: null } });
  assert.deepEqual(store.getState().voice.bands, bands);
  assert.equal(store.getState().voice.level, 0.42);
  sendVoice("idle", null);
  assert.equal(store.getState().voice.bands, undefined);

  // Live Voice defaults cleanly and never populates input transcripts on live_session events.
  assert.equal(store.getState().settings.voice_mode, "live");
  const prevSeq = store.getState().voiceTranscriptSeq;
  listeners.get("voice:state")({
    payload: {
      state: "recording",
      level: 0.35,
      bands,
      live_session: true,
      mode: "live",
      guidance: "Live — speak naturally",
      transcript: "Open Notepad",
    },
  });
  assert.equal(store.getState().voice.live_session, true);
  assert.equal(store.getState().voice.mode, "live");
  const meter = () => listeners.get("voice:meter")({ payload: { level: 0.12, bands, speaking: true } });
  meter();
  assert.equal(store.getState().voice.guidance, "Live — speak naturally");
  assert.equal(store.getState().voice.speaking, true);
  sendVoice("transcribing");
  meter();
  assert.equal(store.getState().voice.state, "transcribing");
  const transcript = "Open Paint and draw a person";
  listeners.get("voice:state")({ payload: { state: "recording", live_session: true, transcript } });
  meter();
  assert.equal(store.getState().voice.transcript, transcript);
  sendVoice("idle");
  meter();
  assert.equal(store.getState().voice.state, "idle");
  assert.equal(store.getState().voice.level, 0);
  assert.equal(store.getState().voiceTranscriptSeq, prevSeq);
});

test("step records preserve optional verification metadata and legacy records", async (t) => {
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
        if (command === "reset_agent_history") return null;
        assert.fail(command);
      },
    },
  };

  initial.initListeners(() => {});

  const legacy = {
    step: 1,
    action_label: "Click",
    detail: "Clicked Search",
    timestamp_ms: 1700000001000,
  };
  const verified = {
    step: 2,
    action_label: "Type",
    detail: "Typed hello",
    timestamp_ms: 1700000002000,
    verification: "Verified",
    target_runtime_id: [42, 7, 1],
    changed: true,
    duration_ms: 142,
  };
  const zeroDuration = {
    step: 3,
    action_label: "Wait",
    detail: "Settled",
    timestamp_ms: 1700000003000,
    verification: "NotApplicable",
    changed: false,
    duration_ms: 0,
  };
  const contradicted = {
    step: 4,
    action_label: "Type",
    detail: "Draft unchanged",
    timestamp_ms: 1700000004000,
    verification: "Contradicted",
    target_runtime_id: null,
    changed: false,
    duration_ms: 310,
  };

  initial.addStep(legacy);
  listeners.get("agent:step")({ payload: verified });
  listeners.get("agent:step")({ payload: zeroDuration });
  initial.addStep(contradicted);

  const steps = store.getState().steps;
  assert.equal(steps.length, 4);
  assert.deepEqual(steps[0], legacy);
  assert.equal("verification" in steps[0], false);
  assert.deepEqual(steps[1], verified);
  assert.equal(steps[1].verification, "Verified");
  assert.deepEqual(steps[1].target_runtime_id, [42, 7, 1]);
  assert.equal(steps[1].changed, true);
  assert.equal(steps[1].duration_ms, 142);
  assert.deepEqual(steps[2], zeroDuration);
  assert.equal(steps[2].duration_ms, 0);
  assert.deepEqual(steps[3], contradicted);
  assert.equal(steps[3].verification, "Contradicted");

  await initial.clearSteps();
  assert.deepEqual(store.getState().steps, []);
});

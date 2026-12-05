import init, { hydrate } from "/pkg/app.js";
init({ module_or_path: "/pkg/app_bg.wasm" }).then(hydrate);

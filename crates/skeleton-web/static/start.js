// Default entry module: mounts the shell with no application hooks.
//
// Applications that generate or preserve display names load their own
// entry module that calls mountShell with hooks instead.

import { mountShell } from "./shell.js";

const root = document.getElementById("localchat");
if (root) {
  mountShell(root);
}

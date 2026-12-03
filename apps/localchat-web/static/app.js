// LocalChat Web entry module.
//
// Mounts the shared browser shell with LocalChat Web's display-name hooks:
//
// - generateName draws a name in this browser with crypto.getRandomValues.
//   The words come from skeleton-core's curated lists, which the server
//   renders into names.js. Sampling follows skeleton-core's
//   generate_display_name: one unbiased index per byte by rejection
//   sampling, in the order adjective, animal, number 00 through 99.
// - validateName gives an early hint using Core's display-name rules. The
//   server validates every submitted name again, and its answer wins.
// - loadName and saveName keep the confirmed name in this browser's
//   localStorage. Nothing else is stored.

import { mountShell, readConfig } from "../shell/shell.js";
import { ADJECTIVES, ANIMALS, SUFFIX_VALUES } from "./names.js";

const STORAGE_KEY = "localchat-web.display-name";
const BYTE_VALUES = 256;
// Each draw rejects fewer than half of all byte values, so a working
// source exhausts this budget with probability below 2^-64.
const MAX_SAMPLING_ATTEMPTS = 64;
const NAME_PATTERN = /^[a-z0-9-]+$/;

// Returns an unbiased index below `bound`, or null if the random source
// keeps returning rejected bytes.
function uniformIndex(bound) {
  const accepted = BYTE_VALUES - (BYTE_VALUES % bound);
  const byte = new Uint8Array(1);
  for (let attempt = 0; attempt < MAX_SAMPLING_ATTEMPTS; attempt += 1) {
    crypto.getRandomValues(byte);
    if (byte[0] < accepted) {
      return byte[0] % bound;
    }
  }
  return null;
}

// Returns a new <adjective>-<animal>-<two-digit-number> name, or null when
// the browser has no usable cryptographic random source.
function generateName() {
  try {
    const adjective = uniformIndex(ADJECTIVES.length);
    const animal = uniformIndex(ANIMALS.length);
    const number = uniformIndex(SUFFIX_VALUES);
    if (adjective === null || animal === null || number === null) {
      return null;
    }
    return `${ADJECTIVES[adjective]}-${ANIMALS[animal]}-${String(number).padStart(2, "0")}`;
  } catch {
    return null;
  }
}

function nameValidator(maxBytes) {
  const encoder = new TextEncoder();
  return (name) => {
    const bytes = encoder.encode(name).length;
    if (bytes === 0) {
      return "Enter a display name.";
    }
    if (bytes > maxBytes) {
      return `Use at most ${maxBytes} characters.`;
    }
    if (!NAME_PATTERN.test(name)) {
      return "Use only lowercase letters, digits, and hyphens.";
    }
    return null;
  };
}

function nameStore(validateName) {
  return {
    load() {
      try {
        const name = window.localStorage.getItem(STORAGE_KEY);
        return name !== null && validateName(name) === null ? name : null;
      } catch {
        return null;
      }
    },
    save(name) {
      if (validateName(name) !== null) {
        return;
      }
      try {
        window.localStorage.setItem(STORAGE_KEY, name);
      } catch {
        // Storage is unavailable or full: the name is used for this page
        // only and offered again as a new suggestion next time.
      }
    },
  };
}

const root = document.getElementById("localchat");
if (root) {
  const validateName = nameValidator(readConfig(root).nameMaxBytes);
  const store = nameStore(validateName);
  mountShell(root, {
    generateName,
    validateName,
    loadName: store.load,
    saveName: store.save,
  });
}

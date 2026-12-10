// Wi-Fi tile: signal bars and which connection changes raise a toast.
import assert from "node:assert/strict";
import { linkChange, wifiBars } from "../src/lib/wifiLink.ts";

const t = (k, v) => (v ? `${k}:${v.name}` : k);
const wifi = (ssid, signal = 80) => ({ kind: "wifi", ssid, signal });
assert.equal(wifiBars(95), 3);
assert.equal(wifiBars(50), 2);
assert.equal(wifiBars(25), 1);
assert.equal(wifiBars(5), 0);
assert.equal(wifiBars(null), 3);
assert.equal(linkChange(null, wifi("Home"), t), null, "first reading is silent");
assert.equal(linkChange(wifi("Home"), wifi("Home", 30), t), null, "signal change is silent");
assert.equal(linkChange(wifi("Home"), wifi("Office"), t), "wifi.joined:Office");
assert.equal(linkChange(wifi("Home"), { kind: "offline" }, t), "wifi.lost");
assert.equal(linkChange({ kind: "offline" }, { kind: "offline" }, t), null);
assert.equal(linkChange({ kind: "offline" }, wifi(null, null), t), null, "waits for the network name");
assert.equal(linkChange({ kind: "offline" }, wifi("Home"), t), "wifi.joined:Home");
assert.equal(linkChange(wifi("Home"), { kind: "ethernet", name: "Ethernet" }, t), "wifi.ethernet");
assert.equal(linkChange({ kind: "ethernet", name: null }, { kind: "ethernet", name: "Ethernet" }, t), null);
console.log("wifi: ok");

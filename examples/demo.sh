#!/bin/sh
# Static sample readings for trying both icon styles without hardware.
cat <<'JSON'
{"version":1,"devices":[
  {"id":"a","name":"Travel mouse","kind":"mouse","battery":84,"connected":true,"charging":false},
  {"id":"b","name":"Travel mouse","kind":"mouse","battery":45,"connected":true,"charging":true},
  {"id":"c","name":"Wireless keyboard","kind":"keyboard","battery":100,"connected":true},
  {"id":"d","name":"Headset","kind":"headset","battery":39,"connected":true},
  {"id":"e","name":"Gamepad","kind":"controller","battery":28,"connected":true}
]}
JSON

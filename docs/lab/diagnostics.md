# Lab protocol: diagnostics (LAB-DIAG-1)

1. Event table: in Event Viewer > Windows Logs > System and Application,
   find any of: a display driver "stopped responding and has recovered"
   event, an application crash event for a game, WHEA-Logger events, an
   unexpected-shutdown (Kernel-Power) event. For each, paste Source/Provider,
   Event ID and the general text. This verifies or corrects
   `features/crash-coach/event-map.pack.json`.
2. Stutter Map: capture 60 s of a scene with known hitches (first-time
   shader compilation after a driver update, or loading a new area) with
   PresentMon; paste the CSV and when you saw the hitches.
3. Rig Report export: paste one exported report and confirm it contains no
   user name, machine name, path with your user folder, IP or serial.

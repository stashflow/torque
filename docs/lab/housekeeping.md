# Lab protocol: housekeeping batch (LAB-HK-1)

Most P10 features are rule packs whose facts need probes that are not written
yet (U-P10-1). Until then their checks report "undetermined". To verify:
1. Startup Steward: run `reg query HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
   and pick an entry; disable it with Torque, confirm the value is gone, Undo,
   confirm the exact data is back. Paste the outputs.
2. Playlists: start "Quiet" (Quiet Mode + Power Steward), confirm the plan and
   services changed, stop it, confirm everything is restored (powercfg,
   services.msc).
3. Library Radar: paste one `appmanifest_*.acf` from your Steam library and one
   Epic `.item` manifest (ProgramData\Epic\EpicGamesLauncher\Data\Manifests) to
   verify the field names (U-P10-2). Remove anything personal first.
4. Maintenance Window: Control Panel > System and Security > Security and
   Maintenance > Automatic Maintenance shows the configurable time (documented).

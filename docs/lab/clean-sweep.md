# Lab protocol: clean-sweep

LAB-CS-1 (run on a lab VM first, then the owner's PC):
1. Note free space (`Get-PSDrive C`).
2. Run a Clean Sweep Preview; paste the candidate list and the skipped list; confirm nothing changed (compare a `dir /s %TEMP%` listing before and after).
3. Quarantine the candidates; confirm free space did not grow (same-volume move); Restore one item and compare its hash (`Get-FileHash`) with the pre-quarantine hash.
4. Purge with confirmation; paste the reported measured freed bytes and the `Get-PSDrive C` delta.
5. Start a game and confirm Clean Sweep refuses to run.

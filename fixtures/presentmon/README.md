# PresentMon CSV fixtures

**Synthesized**, not captured. The headers reproduce the column order that
PresentMon 2.6.1 `PresentMon/CsvOutput.cpp` writes in default metric mode
(commit e580ac87f21ce7885df7bce46d5022ad789a2eac), for the flags Torque's
runner passes; the rows are invented to exercise the parser (NA display
values, CPU metrics written as 0 when missing, NaN GPU metrics printed by
MSVC as `-nan(ind)`, generated frame types). A real capture from the owner's
machine (LAB-TEL-1) replaces these as the authoritative fixture.

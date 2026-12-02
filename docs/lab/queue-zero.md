# Lab protocol: queue-zero

## LAB-QZ-1: queue estimate on real captures
Capture a GPU-bound scene (LAB-RADAR-1 capture A) and paste the CSV. The
estimator's median queue depth (`MsGPULatency − MsCPUBusy` over the frame
interval) should be clearly above 0 uncapped and near 0 with the in-game frame
limit set ~5% below the uncapped average. Paste both CSVs.

## LAB-LAT-1: input-to-photon latency (photodiode)
The latency proxy is not input-to-photon. To measure the real thing:
1. Hardware: a photodiode or light sensor on the monitor (e.g. an
   Arduino-class board with a phototransistor), wired to the same board that
   emits a USB mouse click (or a mouse with an exposed button contact read by
   the board).
2. Scene: a game or the bench rig where a click causes a large brightness
   change (muzzle flash, menu flash).
3. The board timestamps click → brightness threshold crossing; 200+ samples
   per condition, conditions interleaved ABBA (uncapped vs capped).
4. Paste the raw sample times. A/B Proof treats them like any metric.
Until this exists, Queue Zero may only claim `diagnostic_only`.

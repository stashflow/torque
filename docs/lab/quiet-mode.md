# Lab protocol: quiet-mode

1. Pick one non-security background service you are happy to pause (e.g. the search indexer) and add it to the Quiet Mode allowlist.
2. Start a Quiet Mode session, confirm in services.msc it stopped, end the session, confirm it runs again.
3. Repeat with a simulated crash: start a session, kill the Torque service process in Task Manager, restart it; confirm the service was started again by crash recovery.
4. Paste the ledger export and the services.msc states at each step.

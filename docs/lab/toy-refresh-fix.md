# Lab protocol: toy-refresh-fix

Not run on hardware. `toy-refresh-fix` is a simulator-only fixture that
exercises the Feature Factory end to end; it acts only on `hwsim` state and
is never included in a product build. Its only "lab" is
`cargo test -p torque-hwsim --test factory`.

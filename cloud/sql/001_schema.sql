-- Torque cloud schema v1. No personal data: device ids are salted hashes
-- computed on the client; license keys are stored only as hashes; e-mail
-- addresses live only in the outbox until sent (P5 has no mail provider).
CREATE TABLE IF NOT EXISTS licenses (
  id              TEXT PRIMARY KEY,
  key_hash        TEXT NOT NULL UNIQUE,
  payment_intent  TEXT UNIQUE,
  status          TEXT NOT NULL CHECK (status IN ('active', 'revoked', 'review')),
  max_activations INTEGER NOT NULL CHECK (max_activations BETWEEN 1 AND 100),
  created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE IF NOT EXISTS activations (
  license_id   TEXT NOT NULL REFERENCES licenses(id),
  device_hash  TEXT NOT NULL CHECK (device_hash ~ '^[0-9a-f]{64}$'),
  activated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (license_id, device_hash)
);
CREATE TABLE IF NOT EXISTS processed_events (
  event_id     TEXT PRIMARY KEY,
  event_type   TEXT NOT NULL,
  processed_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE IF NOT EXISTS revocation_versions (
  version     INTEGER PRIMARY KEY,
  license_ids JSONB NOT NULL,
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE TABLE IF NOT EXISTS outbox (
  id         BIGSERIAL PRIMARY KEY,
  kind       TEXT NOT NULL,
  recipient  TEXT NOT NULL,
  body       JSONB NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  sent_at    TIMESTAMPTZ
);
CREATE TABLE IF NOT EXISTS telemetry (
  id             BIGSERIAL PRIMARY KEY,
  received_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
  device_hash    TEXT NOT NULL CHECK (device_hash ~ '^[0-9a-f]{64}$'),
  hardware_class TEXT NOT NULL,
  game           TEXT NOT NULL,
  game_build     TEXT NOT NULL,
  setting        TEXT NOT NULL,
  effect_pct     DOUBLE PRECISION NOT NULL,
  ci_lower_pct   DOUBLE PRECISION NOT NULL,
  ci_upper_pct   DOUBLE PRECISION NOT NULL,
  CHECK (ci_lower_pct <= effect_pct AND effect_pct <= ci_upper_pct)
);
CREATE INDEX IF NOT EXISTS telemetry_group ON telemetry (hardware_class, game, game_build, setting);
CREATE TABLE IF NOT EXISTS rig_ladder (
  id             BIGSERIAL PRIMARY KEY,
  device_hash    TEXT NOT NULL CHECK (device_hash ~ '^[0-9a-f]{64}$'),
  gpu_model      TEXT NOT NULL,
  game           TEXT NOT NULL,
  settings_hash  TEXT NOT NULL,
  resolution     TEXT NOT NULL,
  quality_score  DOUBLE PRECISION NOT NULL,
  optimized      BOOLEAN NOT NULL,
  rendered_fps   DOUBLE PRECISION NOT NULL CHECK (rendered_fps > 0)
);

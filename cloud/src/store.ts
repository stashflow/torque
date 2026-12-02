// Storage behind one interface: MemoryStore (tests) and PgStore (Postgres,
// integration-tested against a real server when TORQUE_TEST_PG is set).
import pg from "pg";
import { readFileSync } from "node:fs";

export interface LicenseRow {
  id: string;
  key_hash: string;
  payment_intent: string | null;
  status: "active" | "revoked" | "review";
  max_activations: number;
}

export interface TelemetryRow {
  device_hash: string;
  hardware_class: string;
  game: string;
  game_build: string;
  setting: string;
  effect_pct: number;
  ci_lower_pct: number;
  ci_upper_pct: number;
}

export interface LadderRow {
  device_hash: string;
  gpu_model: string;
  game: string;
  settings_hash: string;
  resolution: string;
  quality_score: number;
  optimized: boolean;
  rendered_fps: number;
}

export type ActivateResult = "activated" | "already" | "limit" | "not_found" | "revoked";

export interface Store {
  /** Records the event id; returns false if it was already processed. */
  markEvent(id: string, type: string): Promise<boolean>;
  createLicense(row: LicenseRow): Promise<void>;
  findByKeyHash(hash: string): Promise<LicenseRow | undefined>;
  findByPaymentIntent(pi: string): Promise<LicenseRow | undefined>;
  setStatus(id: string, status: LicenseRow["status"]): Promise<void>;
  /** Atomic limit check + insert. */
  activate(licenseId: string, deviceHash: string): Promise<ActivateResult>;
  deactivate(licenseId: string, deviceHash: string): Promise<boolean>;
  revokedIds(): Promise<string[]>;
  latestRevocationVersion(): Promise<number>;
  saveRevocationVersion(version: number, ids: string[]): Promise<void>;
  revocationVersionIds(version: number): Promise<string[] | undefined>;
  enqueueMail(kind: string, recipient: string, body: unknown): Promise<void>;
  addTelemetry(r: TelemetryRow): Promise<void>;
  telemetryGroup(hardwareClass: string, game: string, gameBuild: string, setting: string): Promise<TelemetryRow[]>;
  addLadder(r: LadderRow): Promise<void>;
  ladder(game: string, settingsHash: string, resolution: string): Promise<LadderRow[]>;
}

export class MemoryStore implements Store {
  events = new Map<string, string>();
  licenses = new Map<string, LicenseRow>();
  activations = new Map<string, Set<string>>();
  revocations = new Map<number, string[]>();
  outbox: { kind: string; recipient: string; body: unknown }[] = [];
  telemetry: TelemetryRow[] = [];
  ladderRows: LadderRow[] = [];

  async markEvent(id: string, type: string) {
    if (this.events.has(id)) return false;
    this.events.set(id, type);
    return true;
  }
  async createLicense(row: LicenseRow) {
    for (const l of this.licenses.values()) {
      if (l.key_hash === row.key_hash || (row.payment_intent !== null && l.payment_intent === row.payment_intent)) throw new Error("duplicate license");
    }
    this.licenses.set(row.id, { ...row });
  }
  async findByKeyHash(hash: string) {
    return [...this.licenses.values()].find((l) => l.key_hash === hash);
  }
  async findByPaymentIntent(pi: string) {
    return [...this.licenses.values()].find((l) => l.payment_intent === pi);
  }
  async setStatus(id: string, status: LicenseRow["status"]) {
    const l = this.licenses.get(id);
    if (l) l.status = status;
  }
  async activate(id: string, device: string): Promise<ActivateResult> {
    const l = this.licenses.get(id);
    if (!l) return "not_found";
    if (l.status !== "active") return "revoked";
    const set = this.activations.get(id) ?? new Set<string>();
    if (set.has(device)) return "already";
    if (set.size >= l.max_activations) return "limit";
    set.add(device);
    this.activations.set(id, set);
    return "activated";
  }
  async deactivate(id: string, device: string) {
    return this.activations.get(id)?.delete(device) ?? false;
  }
  async revokedIds() {
    return [...this.licenses.values()].filter((l) => l.status === "revoked").map((l) => l.id).sort();
  }
  async latestRevocationVersion() {
    return Math.max(0, ...this.revocations.keys());
  }
  async saveRevocationVersion(v: number, ids: string[]) {
    if (this.revocations.has(v)) throw new Error("version exists");
    this.revocations.set(v, ids);
  }
  async revocationVersionIds(v: number) {
    return this.revocations.get(v);
  }
  async enqueueMail(kind: string, recipient: string, body: unknown) {
    this.outbox.push({ kind, recipient, body });
  }
  async addTelemetry(r: TelemetryRow) {
    this.telemetry.push({ ...r });
  }
  async telemetryGroup(h: string, g: string, b: string, s: string) {
    return this.telemetry.filter((r) => r.hardware_class === h && r.game === g && r.game_build === b && r.setting === s);
  }
  async addLadder(r: LadderRow) {
    this.ladderRows.push({ ...r });
  }
  async ladder(g: string, s: string, res: string) {
    return this.ladderRows.filter((r) => r.game === g && r.settings_hash === s && r.resolution === res);
  }
}

export class PgStore implements Store {
  private pool: pg.Pool;

  constructor(pool: pg.Pool) {
    this.pool = pool;
  }

  static async connect(config: pg.PoolConfig): Promise<PgStore> {
    const pool = new pg.Pool({ max: 5, ...config });
    await pool.query(readFileSync(new URL("../sql/001_schema.sql", import.meta.url), "utf8"));
    return new PgStore(pool);
  }

  async close() {
    await this.pool.end();
  }

  async markEvent(id: string, type: string) {
    const r = await this.pool.query("INSERT INTO processed_events (event_id, event_type) VALUES ($1, $2) ON CONFLICT DO NOTHING", [id, type]);
    return r.rowCount === 1;
  }
  async createLicense(row: LicenseRow) {
    await this.pool.query(
      "INSERT INTO licenses (id, key_hash, payment_intent, status, max_activations) VALUES ($1, $2, $3, $4, $5)",
      [row.id, row.key_hash, row.payment_intent, row.status, row.max_activations],
    );
  }
  private async one(sql: string, args: unknown[]): Promise<LicenseRow | undefined> {
    const r = await this.pool.query<LicenseRow>(sql, args);
    return r.rows[0];
  }
  async findByKeyHash(hash: string) {
    return this.one("SELECT id, key_hash, payment_intent, status, max_activations FROM licenses WHERE key_hash = $1", [hash]);
  }
  async findByPaymentIntent(pi: string) {
    return this.one("SELECT id, key_hash, payment_intent, status, max_activations FROM licenses WHERE payment_intent = $1", [pi]);
  }
  async setStatus(id: string, status: LicenseRow["status"]) {
    await this.pool.query("UPDATE licenses SET status = $2 WHERE id = $1", [id, status]);
  }
  async activate(id: string, device: string): Promise<ActivateResult> {
    const c = await this.pool.connect();
    try {
      await c.query("BEGIN");
      // Row lock serializes concurrent activations of one license.
      const l = (await c.query<LicenseRow>("SELECT status, max_activations FROM licenses WHERE id = $1 FOR UPDATE", [id])).rows[0];
      let res: ActivateResult;
      if (!l) res = "not_found";
      else if (l.status !== "active") res = "revoked";
      else {
        const has = await c.query("SELECT 1 FROM activations WHERE license_id = $1 AND device_hash = $2", [id, device]);
        const n = Number((await c.query<{ n: string }>("SELECT count(*) AS n FROM activations WHERE license_id = $1", [id])).rows[0]!.n);
        if (has.rowCount) res = "already";
        else if (n >= l.max_activations) res = "limit";
        else {
          await c.query("INSERT INTO activations (license_id, device_hash) VALUES ($1, $2)", [id, device]);
          res = "activated";
        }
      }
      await c.query("COMMIT");
      return res;
    } catch (e) {
      await c.query("ROLLBACK");
      throw e;
    } finally {
      c.release();
    }
  }
  async deactivate(id: string, device: string) {
    const r = await this.pool.query("DELETE FROM activations WHERE license_id = $1 AND device_hash = $2", [id, device]);
    return r.rowCount === 1;
  }
  async revokedIds() {
    return (await this.pool.query<{ id: string }>("SELECT id FROM licenses WHERE status = 'revoked' ORDER BY id")).rows.map((r) => r.id);
  }
  async latestRevocationVersion() {
    return Number((await this.pool.query<{ v: number | null }>("SELECT max(version) AS v FROM revocation_versions")).rows[0]!.v ?? 0);
  }
  async saveRevocationVersion(v: number, ids: string[]) {
    await this.pool.query("INSERT INTO revocation_versions (version, license_ids) VALUES ($1, $2)", [v, JSON.stringify(ids)]);
  }
  async revocationVersionIds(v: number) {
    const r = await this.pool.query<{ license_ids: string[] }>("SELECT license_ids FROM revocation_versions WHERE version = $1", [v]);
    return r.rows[0]?.license_ids;
  }
  async enqueueMail(kind: string, recipient: string, body: unknown) {
    await this.pool.query("INSERT INTO outbox (kind, recipient, body) VALUES ($1, $2, $3)", [kind, recipient, JSON.stringify(body)]);
  }
  async addTelemetry(r: TelemetryRow) {
    await this.pool.query(
      "INSERT INTO telemetry (device_hash, hardware_class, game, game_build, setting, effect_pct, ci_lower_pct, ci_upper_pct) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
      [r.device_hash, r.hardware_class, r.game, r.game_build, r.setting, r.effect_pct, r.ci_lower_pct, r.ci_upper_pct],
    );
  }
  async telemetryGroup(h: string, g: string, b: string, s: string) {
    return (await this.pool.query<TelemetryRow>(
      "SELECT device_hash, hardware_class, game, game_build, setting, effect_pct, ci_lower_pct, ci_upper_pct FROM telemetry WHERE hardware_class=$1 AND game=$2 AND game_build=$3 AND setting=$4",
      [h, g, b, s],
    )).rows;
  }
  async addLadder(r: LadderRow) {
    await this.pool.query(
      "INSERT INTO rig_ladder (device_hash, gpu_model, game, settings_hash, resolution, quality_score, optimized, rendered_fps) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
      [r.device_hash, r.gpu_model, r.game, r.settings_hash, r.resolution, r.quality_score, r.optimized, r.rendered_fps],
    );
  }
  async ladder(g: string, s: string, res: string) {
    return (await this.pool.query<LadderRow>(
      "SELECT device_hash, gpu_model, game, settings_hash, resolution, quality_score, optimized, rendered_fps FROM rig_ladder WHERE game=$1 AND settings_hash=$2 AND resolution=$3",
      [g, s, res],
    )).rows;
  }
}

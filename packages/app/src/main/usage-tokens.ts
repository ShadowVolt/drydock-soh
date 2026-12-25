// SPDX-License-Identifier: MIT
// The tokens Claude uses in the pane: Claude Code's own telemetry, sent to a listener on this PC. It is asked for by
// environment variables given to that one process, so nothing of the user's settings changes, and it is never given to
// Claude started anywhere else. The listener takes calls from 127.0.0.1 alone, on a port the system picks, with a random
// path that only the process it started knows; it keeps counts and model names and drops everything else unread.
// The names of the variables, events and attributes are Claude Code's (https://code.claude.com/docs/en/monitoring-usage).
import { randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { createServer, type IncomingMessage, type Server, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';
import { homedir } from 'node:os';
import { join } from 'node:path';
import type { TokenCount } from '../shared/usage';

/** Tokens a session used since the last such report. */
export interface TokensUsed {
  session: string;
  model: string;
  tokens: TokenCount;
}

/** The largest report taken. */
export const BODY_LIMIT = 1024 * 1024;
/** How often an open listener looks whether any Claude is left to report to it. */
const IDLE_CHECK_MS = 60_000;

type Env = Readonly<Record<string, string | undefined>>;

const isRecord = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === 'object' && !Array.isArray(v);
const list = (v: unknown): Record<string, unknown>[] => (Array.isArray(v) ? v.filter(isRecord) : []);

/** A variable that says the user has telemetry of their own. */
const OWN_TELEMETRY = /^(OTEL_|CLAUDE_CODE_ENABLE_TELEMETRY$|CLAUDE_CODE_ENHANCED_TELEMETRY|BETA_TRACING)/i;
/** A model's public name. Anything else (an ARN holds an account's number) is 'unknown'. */
const MODEL_NAME = /^([a-z]{2,6}\.anthropic\.|anthropic\.)?claude[A-Za-z0-9.@:[\]-]{0,60}$/;

/** Where managed settings are, by system. */
function managedSettings(env: Env): string[] {
  if (process.platform === 'win32') return [join(env.ProgramFiles ?? 'C:\\Program Files', 'ClaudeCode', 'managed-settings.json'), join(env.ProgramData ?? 'C:\\ProgramData', 'ClaudeCode', 'managed-settings.json')];
  return [process.platform === 'darwin' ? '/Library/Application Support/ClaudeCode/managed-settings.json' : '/etc/claude-code/managed-settings.json'];
}

/** Whether the environment or Claude's settings set telemetry up, or that can't be told. */
function hasOwnTelemetry(env: Env): boolean {
  if (Object.keys(env).some((k) => env[k] !== undefined && OWN_TELEMETRY.test(k))) return true;
  const user = env.CLAUDE_CONFIG_DIR ?? join(env.USERPROFILE ?? env.HOME ?? homedir(), '.claude');
  return [join(user, 'settings.json'), ...managedSettings(env)].some((file) => {
    try {
      const s: unknown = JSON.parse(readFileSync(file, 'utf8').replace(/^\uFEFF/, ''));
      if (!isRecord(s)) return true;
      return s.otelHeadersHelper !== undefined || (isRecord(s.env) && Object.keys(s.env).some((k) => OWN_TELEMETRY.test(k)));
    } catch (e) {
      // No file is no telemetry. One that can't be read might have some.
      return !(isRecord(e) && (e.code === 'ENOENT' || e.code === 'ENOTDIR'));
    }
  });
}

/**
 * The counts of one report (OTLP logs as JSON), a model each: the api_request events' four figures and model name.
 * Nothing else of it is looked at, so prompts, replies, account and session fields go nowhere.
 */
export function usageOf(body: unknown): { model: string; tokens: TokenCount }[] {
  const by = new Map<string, TokenCount>();
  const records = list(isRecord(body) ? body.resourceLogs : null)
    .flatMap((r) => list(r.scopeLogs))
    .flatMap((s) => list(s.logRecords));
  for (const record of records) {
    const values = new Map<unknown, Record<string, unknown>>();
    for (const a of list(record.attributes)) if (isRecord(a.value)) values.set(a.key, a.value);
    const name = values.get('event.name')?.stringValue;
    if (name !== 'api_request' && !(isRecord(record.body) && record.body.stringValue === 'claude_code.api_request')) continue;
    const count = (key: string): number | null => {
      const v = values.get(key);
      // OTLP writes a 64-bit integer as a string.
      const raw = v?.intValue ?? v?.doubleValue ?? v?.stringValue;
      const n = typeof raw === 'number' || (typeof raw === 'string' && /^\d+$/.test(raw)) ? Number(raw) : NaN;
      return Number.isSafeInteger(n) && n >= 0 ? n : null;
    };
    const said = values.get('model')?.stringValue;
    const model = typeof said === 'string' && MODEL_NAME.test(said) ? said : 'unknown';
    const sum = by.get(model) ?? { input: null, output: null, cacheRead: null, cacheWrite: null };
    for (const [kind, key] of [['input', 'input_tokens'], ['output', 'output_tokens'], ['cacheRead', 'cache_read_tokens'], ['cacheWrite', 'cache_creation_tokens']] as const) {
      const n = count(key);
      if (n !== null) sum[kind] = (sum[kind] ?? 0) + n;
    }
    if (Object.values(sum).some((n) => n !== null)) by.set(model, sum);
  }
  return [...by].map(([model, tokens]) => ({ model, tokens }));
}

export class TokenListener {
  /** The session of each path handed out. */
  private readonly sessions = new Map<string, string>();
  private server: Server | null = null;
  private port: Promise<number> | null = null;
  private check: ReturnType<typeof setInterval> | null = null;

  constructor(
    readonly d: {
      used(u: TokensUsed): void;
      log(m: string): void;
      /** Whether any pane runs Claude. Once none does, the listener closes. */
      running?(): boolean;
    },
  ) {}

  /**
   * The variables that make a `claude` with this session id report here, starting the listener first. Null when the
   * environment or the user's Claude settings have telemetry of their own, which is left as it is, or when no port opens.
   */
  async environment(session: string, env: Env): Promise<Record<string, string> | null> {
    let port: number;
    try {
      if (hasOwnTelemetry(env)) return null;
      port = await (this.port ??= this.listen());
    } catch (e) {
      this.close();
      this.d.log(`Claude's tokens won't be counted: no port (${isRecord(e) && typeof e.code === 'string' ? e.code : 'error'})`);
      return null;
    }
    const path = `/${randomBytes(24).toString('hex')}/v1/logs`;
    this.sessions.set(path, session);
    // A proxy of the user's must not get what is meant for this PC.
    const direct = [env.NO_PROXY ?? env.no_proxy, '127.0.0.1'].filter(Boolean).join(',');
    return {
      CLAUDE_CODE_ENABLE_TELEMETRY: '1',
      OTEL_LOGS_EXPORTER: 'otlp',
      OTEL_METRICS_EXPORTER: 'none',
      OTEL_TRACES_EXPORTER: 'none',
      OTEL_EXPORTER_OTLP_LOGS_PROTOCOL: 'http/json',
      OTEL_EXPORTER_OTLP_LOGS_ENDPOINT: `http://127.0.0.1:${port}${path}`,
      OTEL_LOGS_EXPORT_INTERVAL: '5000',
      OTEL_METRICS_INCLUDE_ACCOUNT_UUID: 'false',
      // What would add content (OTEL_LOG_USER_PROMPTS and the like) is off unless set, so none of it is set.
      NO_PROXY: direct,
      no_proxy: direct,
    };
  }

  close(): void {
    if (this.check !== null) clearInterval(this.check);
    this.check = null;
    this.server?.close();
    this.server?.closeAllConnections();
    this.server = null;
    this.port = null;
    this.sessions.clear();
  }

  private listen(): Promise<number> {
    const server = createServer((req, res) => this.take(req, res));
    this.server = server;
    server.maxConnections = 8;
    server.headersTimeout = 5000;
    server.requestTimeout = 10_000;
    server.unref();
    // Two looks in a row, so a Claude that is only now starting isn't taken for one that ended.
    let idle = 0;
    this.check = setInterval(() => {
      try {
        idle = this.d.running?.() === false ? idle + 1 : 0;
        if (idle >= 2) this.close();
      } catch {
        idle = 0;
      }
    }, IDLE_CHECK_MS);
    this.check.unref();
    return new Promise((done, fail) => {
      server.once('error', fail);
      server.listen(0, '127.0.0.1', () => {
        server.on('error', () => this.close());
        done((server.address() as AddressInfo).port);
      });
    });
  }

  private take(req: IncomingMessage, res: ServerResponse): void {
    const answer = (status: number): void => {
      res.writeHead(status, { 'content-type': 'application/json', connection: 'close' });
      res.end(status === 200 ? '{}' : '');
    };
    req.on('error', () => undefined);
    const session = this.sessions.get(req.url ?? '');
    if (req.method !== 'POST' || session === undefined) return answer(404);
    if ((req.headers['content-encoding'] ?? 'identity') !== 'identity') return answer(415);
    const parts: Buffer[] = [];
    let size = 0;
    req.on('data', (part: Buffer) => {
      size += part.length;
      if (size <= BODY_LIMIT) parts.push(part);
      else {
        parts.length = 0;
        req.destroy();
      }
    });
    req.on('end', () => {
      try {
        for (const u of usageOf(JSON.parse(Buffer.concat(parts).toString('utf8')))) this.d.used({ session, ...u });
        answer(200);
      } catch {
        // The body is never put into a message.
        answer(400);
      }
    });
  }
}

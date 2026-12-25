// SPDX-License-Identifier: MIT
import { expect, it } from 'vitest';
import { TokenListener, usageOf } from '../src/main/usage-tokens';

const attr = (key: string, value: object): object => ({ key, value });
const report = (...attributes: object[]): object => ({ resourceLogs: [{ scopeLogs: [{ logRecords: [{ attributes }] }] }] });

it('keeps the counts and the model of a request, and nothing else that came with them', () => {
  const got = usageOf(
    report(
      attr('event.name', { stringValue: 'api_request' }),
      attr('model', { stringValue: 'claude-opus-5-6' }),
      attr('input_tokens', { intValue: '12' }),
      attr('output_tokens', { intValue: 3 }),
      attr('user.email', { stringValue: 'a@b.test' }),
      attr('prompt', { stringValue: 'Secret words' }),
    ),
  );
  expect(got).toEqual([{ model: 'claude-opus-5-6', tokens: { input: 12, output: 3, cacheRead: null, cacheWrite: null } }]);
  expect(usageOf(report(attr('event.name', { stringValue: 'user_prompt' }), attr('input_tokens', { intValue: 1 })))).toEqual([]);
  const arn = report(attr('event.name', { stringValue: 'api_request' }), attr('model', { stringValue: 'arn:aws:bedrock:x:123456789012:p/claude' }), attr('input_tokens', { intValue: 1 }));
  expect(usageOf(arn)[0]!.model).toBe('unknown');
});

it('leaves telemetry of the user’s own alone', async () => {
  const listener = new TokenListener({ used: () => undefined, log: () => undefined });
  expect(await listener.environment('S', { OTEL_EXPORTER_OTLP_ENDPOINT: 'http://example.test' })).toBeNull();
  listener.close();
});

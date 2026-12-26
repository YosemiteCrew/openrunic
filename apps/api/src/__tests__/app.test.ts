import { AdapterRegistry } from '@openrunic/adapters';
import { FHIR_VERSION, type CapabilityStatement, type OperationOutcome } from '@openrunic/fhir';
import { describe, expect, it, vi } from 'vitest';

import { createApp } from '../app.js';
import { createMemoryAuditSink } from '../audit/memory-sink.js';
import { createStaticPrincipalResolver } from '../auth/static-resolver.js';
import { createMemoryRepositoryRegistry } from '../repositories/memory.js';

import { bearer, createTestApp, TOKENS } from './support.js';

describe('createApp', () => {
  it('GET /healthz reports service health without a token', async () => {
    const { app } = createTestApp();
    const res = await app.request('/healthz');

    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ status: 'ok', service: 'openrunic-api' });
    expect(res.headers.get('x-content-type-options')).toBe('nosniff');
  });

  it('echoes a request id on every response', async () => {
    const { app } = createTestApp();
    const res = await app.request('/healthz');

    expect(res.headers.get('x-request-id')).toMatch(/^[0-9a-f-]{36}$/);
  });

  it('GET /fhir/metadata serves a FHIR R4 CapabilityStatement', async () => {
    const { app } = createTestApp();
    const res = await app.request('/fhir/metadata');

    expect(res.status).toBe(200);
    expect(res.headers.get('content-type')).toBe('application/fhir+json');

    const body = (await res.json()) as CapabilityStatement;
    expect(body.resourceType).toBe('CapabilityStatement');
    expect(body.status).toBe('active');
    expect(body.kind).toBe('instance');
    expect(body.fhirVersion).toBe(FHIR_VERSION);
    expect(body.format).toEqual(['application/fhir+json']);
    expect(body.software).toMatchObject({ name: 'openrunic' });
  });

  it('unknown /fhir/* routes return a 404 OperationOutcome', async () => {
    const { app } = createTestApp();
    // A resource type this server does not serve at all, rather than one it
    // serves with an id that happens to be malformed: those are different
    // failures and only one of them is this test's subject.
    const res = await app.request('/fhir/Medication/does-not-exist', {
      headers: bearer(TOKENS.clinicianA),
    });

    expect(res.status).toBe(404);
    expect(res.headers.get('content-type')).toBe('application/fhir+json');

    const body = (await res.json()) as OperationOutcome;
    expect(body.resourceType).toBe('OperationOutcome');
    expect(body.issue[0]).toMatchObject({ severity: 'error', code: 'not-found' });
  });

  it('non-GET requests to an unserved /fhir path also return the FHIR 404', async () => {
    const { app } = createTestApp();
    const res = await app.request('/fhir/Observation', {
      method: 'POST',
      headers: bearer(TOKENS.clinicianA),
    });

    expect(res.status).toBe(404);
    expect(((await res.json()) as OperationOutcome).resourceType).toBe('OperationOutcome');
  });

  it('unknown non-FHIR routes return a problem document, not a FHIR outcome', async () => {
    const { app } = createTestApp();
    const res = await app.request('/nope', { headers: bearer(TOKENS.clinicianA) });

    expect(res.status).toBe(404);
    expect(res.headers.get('content-type')).toBe('application/problem+json');
  });

  it('answers an unknown path anonymously with 401, never with a 404 that maps the API', async () => {
    const { app } = createTestApp();

    expect((await app.request('/nope')).status).toBe(401);
  });

  it('enables request logging outside the test environment', async () => {
    const logSpy = vi.spyOn(console, 'log').mockImplementation(() => undefined);
    vi.stubEnv('NODE_ENV', 'development');
    try {
      const devApp = createApp();
      const res = await devApp.request('/healthz');
      expect(res.status).toBe(200);
      expect(logSpy).toHaveBeenCalled();
    } finally {
      vi.unstubAllEnvs();
      logSpy.mockRestore();
    }
  });

  it('renders an unexpected exception as a bare 500 that leaks nothing', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    // A resolver that throws produces an ordinary Error rather than an ApiError,
    // which is the path the generic 500 handler exists for.
    const exploding = createApp({
      repositories: createMemoryRepositoryRegistry(),
      auditSink: createMemoryAuditSink(),
      principalResolver: {
        resolve() {
          throw new Error('BOOM: postgres://USER:PASSWORD@db/emr');
        },
      },
    });

    const res = await exploding.request('/bff/v0/patients', { headers: bearer('anything') });
    expect(res.status).toBe(500);

    const body = await res.text();
    expect(body).not.toContain('BOOM');
    expect(body).not.toContain('hunter2');
    expect(body).toContain('request id');
    expect(errorSpy).toHaveBeenCalled();
    errorSpy.mockRestore();
  });

  it('refuses the development defaults under NODE_ENV=production', () => {
    vi.stubEnv('NODE_ENV', 'production');
    try {
      expect(() => createApp()).toThrow(/repositories, principalResolver, auditSink, adapters/);
      expect(() =>
        createApp({
          repositories: createMemoryRepositoryRegistry(),
          auditSink: createMemoryAuditSink(),
          principalResolver: createStaticPrincipalResolver(new Map()),
          // A mock telehealth vendor issues join links at an address that can
          // never resolve. Nothing about that fails at boot; it fails with a
          // patient already waiting, so production has to name a real one.
          adapters: new AdapterRegistry(),
        })
      ).not.toThrow();
    } finally {
      vi.unstubAllEnvs();
    }
  });
});

describe('browser calls from another web address', () => {
  const WEB = 'https://emr.example.invalid';
  const preflight = (origin: string): RequestInit => ({
    method: 'OPTIONS',
    headers: {
      origin,
      'access-control-request-method': 'POST',
      'access-control-request-headers': 'authorization,content-type',
    },
  });

  it('are told nothing when no address is allowed, which is the default', async () => {
    const { app } = createTestApp();

    const pre = await app.request('/bff/v0/patients', preflight(WEB));
    expect(pre.status).toBe(401);
    expect(pre.headers.get('access-control-allow-origin')).toBeNull();

    const res = await app.request('/healthz', { headers: { origin: WEB } });
    expect(res.headers.get('access-control-allow-origin')).toBeNull();
  });

  it('answers the preflight of an allowed address without a token', async () => {
    const { app } = createTestApp({ allowedOrigins: [WEB] });
    const res = await app.request('/bff/v0/patients', preflight(WEB));

    expect(res.status).toBe(204);
    expect(res.headers.get('access-control-allow-origin')).toBe(WEB);
    expect(res.headers.get('access-control-allow-headers')).toBe('authorization,content-type');
    expect(res.headers.get('access-control-allow-methods')).toContain('POST');
    expect(res.headers.get('access-control-allow-credentials')).toBeNull();
    expect(res.headers.get('vary')).toContain('Origin');
  });

  it('names the allowed address on the real response, and still requires the token', async () => {
    const { app } = createTestApp({ allowedOrigins: [WEB] });

    const ok = await app.request('/bff/v0/patients', {
      headers: { ...bearer(TOKENS.clinicianA), origin: WEB },
    });
    expect(ok.status).toBe(200);
    expect(ok.headers.get('access-control-allow-origin')).toBe(WEB);

    const signedOut = await app.request('/bff/v0/patients', { headers: { origin: WEB } });
    expect(signedOut.status).toBe(401);
    expect(signedOut.headers.get('access-control-allow-origin')).toBe(WEB);
  });

  it.each(['https://other.example.invalid', 'https://emr.example.invalid.evil.invalid', 'null'])(
    'never names an address that is not on the list: %s',
    async (origin) => {
      const { app } = createTestApp({ allowedOrigins: [WEB] });

      const pre = await app.request('/bff/v0/patients', preflight(origin));
      expect(pre.headers.get('access-control-allow-origin')).toBeNull();

      const res = await app.request('/bff/v0/patients', {
        headers: { ...bearer(TOKENS.clinicianA), origin },
      });
      expect(res.headers.get('access-control-allow-origin')).toBeNull();
    }
  );
});

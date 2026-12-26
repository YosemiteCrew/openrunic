import { describe, expect, it, vi, beforeEach, afterAll } from 'vitest';
import {
  createPortalHostedSynthesiser,
  createPortalHostedReadbackEgress,
} from '../hosted-readback.js';
import type { PlaybackHandlers } from '@openrunic/voice';

describe('createPortalHostedSynthesiser', () => {
  const originalEnv = { ...process.env };
  const originalFetch = globalThis.fetch;
  const originalAudio = globalThis.Audio;

  beforeEach(() => {
    vi.resetModules();
    process.env = { ...originalEnv };
    globalThis.fetch = originalFetch;
    globalThis.Audio = originalAudio;
    // The module under test only passes the URL on to Audio, which every test
    // here replaces, so a fixed string stands in for a real object URL.
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:hosted-readback-test');
  });

  afterAll(() => {
    process.env = originalEnv;
    globalThis.fetch = originalFetch;
    globalThis.Audio = originalAudio;
  });

  it('returns null when endpoint is not configured', () => {
    delete process.env.NEXT_PUBLIC_HOSTED_VOICE_ENDPOINT;
    delete process.env.NEXT_PUBLIC_HOSTED_VOICE_AGREEMENT;
    delete process.env.OPENRUNIC_HOSTED_VOICE_ENDPOINT;
    delete process.env.OPENRUNIC_HOSTED_VOICE_AGREEMENT;

    expect(createPortalHostedSynthesiser()).toBeNull();
    expect(createPortalHostedReadbackEgress()).toBeNull();
  });

  it('returns null when agreement is not configured', () => {
    process.env.NEXT_PUBLIC_HOSTED_VOICE_ENDPOINT = 'https://tts.example.com/synthesize';
    delete process.env.NEXT_PUBLIC_HOSTED_VOICE_AGREEMENT;

    expect(createPortalHostedSynthesiser()).toBeNull();
    expect(createPortalHostedReadbackEgress()).toBeNull();
  });

  it('creates a synthesiser when both endpoint and agreement are configured', () => {
    process.env.NEXT_PUBLIC_HOSTED_VOICE_ENDPOINT = 'https://tts.example.com/synthesize';
    process.env.NEXT_PUBLIC_HOSTED_VOICE_AGREEMENT = 'Executed voice-processing agreement';
    process.env.NEXT_PUBLIC_HOSTED_VOICE_LANGUAGES = 'en-GB,en-US,es-ES';

    const synthesiser = createPortalHostedSynthesiser();
    const egress = createPortalHostedReadbackEgress();

    expect(synthesiser).not.toBeNull();
    expect(egress).not.toBeNull();
    expect(egress).toEqual({
      endpoint: 'https://tts.example.com/synthesize',
      agreement: 'Executed voice-processing agreement',
    });
    expect(synthesiser!.languages).toEqual(['en-GB', 'en-US', 'es-ES']);
  });

  it('falls back to OPENRUNIC_ prefixed env vars', () => {
    delete process.env.NEXT_PUBLIC_HOSTED_VOICE_ENDPOINT;
    delete process.env.NEXT_PUBLIC_HOSTED_VOICE_AGREEMENT;
    delete process.env.NEXT_PUBLIC_HOSTED_VOICE_LANGUAGES;

    process.env.OPENRUNIC_HOSTED_VOICE_ENDPOINT = 'https://tts.example.com/synthesize';
    process.env.OPENRUNIC_HOSTED_VOICE_AGREEMENT = 'Executed voice-processing agreement';
    process.env.OPENRUNIC_HOSTED_VOICE_LANGUAGES = 'en-GB,en-US,es-ES';

    const synthesiser = createPortalHostedSynthesiser();
    const egress = createPortalHostedReadbackEgress();

    expect(synthesiser).not.toBeNull();
    expect(egress).not.toBeNull();
    expect(egress).toEqual({
      endpoint: 'https://tts.example.com/synthesize',
      agreement: 'Executed voice-processing agreement',
    });
    expect(synthesiser!.languages).toEqual(['en-GB', 'en-US', 'es-ES']);
  });

  it('defaults to en-GB when no languages are configured', () => {
    process.env.NEXT_PUBLIC_HOSTED_VOICE_ENDPOINT = 'https://tts.example.com/synthesize';
    process.env.NEXT_PUBLIC_HOSTED_VOICE_AGREEMENT = 'Executed voice-processing agreement';
    delete process.env.NEXT_PUBLIC_HOSTED_VOICE_LANGUAGES;

    const synthesiser = createPortalHostedSynthesiser();
    expect(synthesiser).not.toBeNull();
    expect(synthesiser!.languages).toEqual(['en-GB']);
  });

  it('calls the TTS endpoint with the correct payload', async () => {
    process.env.NEXT_PUBLIC_HOSTED_VOICE_ENDPOINT = 'https://tts.example.com/synthesize';
    process.env.NEXT_PUBLIC_HOSTED_VOICE_AGREEMENT = 'Executed voice-processing agreement';

    const synthesiser = createPortalHostedSynthesiser();
    expect(synthesiser).not.toBeNull();

    const mockAudioBlob = new Blob(['audio data'], { type: 'audio/mpeg' });
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      blob: () => Promise.resolve(mockAudioBlob),
    });
    globalThis.fetch = fetchMock;

    globalThis.Audio = vi.fn(() => ({
      play: vi.fn().mockResolvedValue(undefined),
      pause: vi.fn(),
      src: '',
      onended: null,
      onerror: null,
    })) as unknown as typeof Audio;

    const handlers: PlaybackHandlers = {
      started: vi.fn(),
      finished: vi.fn(),
      failed: vi.fn(),
    };

    synthesiser!.play({ text: 'Hello world', language: 'en-GB' }, handlers);

    await new Promise((resolve) => setTimeout(resolve, 10));

    expect(fetchMock).toHaveBeenCalledWith('https://tts.example.com/synthesize', {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        Accept: 'audio/*, */*',
      },
      body: JSON.stringify({ text: 'Hello world', language: 'en-GB' }),
      signal: expect.any(AbortSignal),
    });
  });

  it('handles fetch errors', async () => {
    process.env.NEXT_PUBLIC_HOSTED_VOICE_ENDPOINT = 'https://tts.example.com/synthesize';
    process.env.NEXT_PUBLIC_HOSTED_VOICE_AGREEMENT = 'Executed voice-processing agreement';

    const synthesiser = createPortalHostedSynthesiser();
    expect(synthesiser).not.toBeNull();

    const fetchMock = vi.fn().mockRejectedValue(new Error('Network error'));
    globalThis.fetch = fetchMock;

    const handlers: PlaybackHandlers = {
      started: vi.fn(),
      finished: vi.fn(),
      failed: vi.fn(),
    };

    synthesiser!.play({ text: 'Hello world', language: 'en-GB' }, handlers);

    await new Promise((resolve) => setTimeout(resolve, 10));

    expect(handlers.failed).toHaveBeenCalled();
    expect(handlers.started).not.toHaveBeenCalled();
  });

  it('handles non-ok responses', async () => {
    process.env.NEXT_PUBLIC_HOSTED_VOICE_ENDPOINT = 'https://tts.example.com/synthesize';
    process.env.NEXT_PUBLIC_HOSTED_VOICE_AGREEMENT = 'Executed voice-processing agreement';

    const synthesiser = createPortalHostedSynthesiser();
    expect(synthesiser).not.toBeNull();

    const fetchMock = vi.fn().mockResolvedValue({
      ok: false,
      status: 500,
    });
    globalThis.fetch = fetchMock;

    const handlers: PlaybackHandlers = {
      started: vi.fn(),
      finished: vi.fn(),
      failed: vi.fn(),
    };

    synthesiser!.play({ text: 'Hello world', language: 'en-GB' }, handlers);

    await new Promise((resolve) => setTimeout(resolve, 10));

    expect(handlers.failed).toHaveBeenCalled();
    expect(handlers.started).not.toHaveBeenCalled();
  });

  it.each([
    ['ended', 'finished'],
    ['error', 'failed'],
  ] as const)('reports audio %s', async (event, handler) => {
    process.env.NEXT_PUBLIC_HOSTED_VOICE_ENDPOINT = 'https://tts.example.com/synthesize';
    process.env.NEXT_PUBLIC_HOSTED_VOICE_AGREEMENT = 'Executed voice-processing agreement';
    globalThis.fetch = vi.fn().mockResolvedValue({
      ok: true,
      blob: () => Promise.resolve(new Blob(['audio data'], { type: 'audio/mpeg' })),
    });
    let audio: { onended: (() => void) | null; onerror: (() => void) | null } | null = null;
    const rememberAudio = (value: NonNullable<typeof audio>) => {
      audio = value;
    };
    globalThis.Audio = class {
      play = vi.fn().mockResolvedValue(undefined);
      pause = vi.fn();
      src = '';
      onended: (() => void) | null = null;
      onerror: (() => void) | null = null;

      constructor() {
        rememberAudio(this);
      }
    } as unknown as typeof Audio;
    const handlers: PlaybackHandlers = {
      started: vi.fn(),
      finished: vi.fn(),
      failed: vi.fn(),
    };

    createPortalHostedSynthesiser()!.play({ text: 'Hello', language: 'en-GB' }, handlers);
    await new Promise((resolve) => setTimeout(resolve, 10));
    if (event === 'ended') audio!.onended!();
    else audio!.onerror!();

    expect(handlers[handler]).toHaveBeenCalledOnce();
  });

  it('aborts and pauses playback when stopped', async () => {
    process.env.NEXT_PUBLIC_HOSTED_VOICE_ENDPOINT = 'https://tts.example.com/synthesize';
    process.env.NEXT_PUBLIC_HOSTED_VOICE_AGREEMENT = 'Executed voice-processing agreement';
    globalThis.fetch = vi.fn().mockResolvedValue({
      ok: true,
      blob: () => Promise.resolve(new Blob(['audio data'], { type: 'audio/mpeg' })),
    });
    const pause = vi.fn();
    const revokeObjectURL = vi.spyOn(URL, 'revokeObjectURL');
    globalThis.Audio = class {
      play = vi.fn().mockResolvedValue(undefined);
      pause = pause;
      src = '';
      onended = null;
      onerror = null;
    } as unknown as typeof Audio;
    const handlers: PlaybackHandlers = {
      started: vi.fn(),
      finished: vi.fn(),
      failed: vi.fn(),
    };

    const playback = createPortalHostedSynthesiser()!.play(
      { text: 'Hello', language: 'en-GB' },
      handlers
    );
    await new Promise((resolve) => setTimeout(resolve, 10));
    playback.stop();

    expect(pause).toHaveBeenCalledOnce();
    expect(revokeObjectURL).toHaveBeenCalledOnce();
  });

  it('reports started once the audio begins to play', async () => {
    process.env.NEXT_PUBLIC_HOSTED_VOICE_ENDPOINT = 'https://tts.example.com/synthesize';
    process.env.NEXT_PUBLIC_HOSTED_VOICE_AGREEMENT = 'Executed voice-processing agreement';
    globalThis.fetch = vi.fn().mockResolvedValue({
      ok: true,
      blob: () => Promise.resolve(new Blob(['audio data'], { type: 'audio/mpeg' })),
    });
    globalThis.Audio = class {
      play = vi.fn().mockResolvedValue(undefined);
      pause = vi.fn();
      src = '';
      onended = null;
      onerror = null;
    } as unknown as typeof Audio;
    const handlers: PlaybackHandlers = { started: vi.fn(), finished: vi.fn(), failed: vi.fn() };

    createPortalHostedSynthesiser()!.play({ text: 'Hello', language: 'en-GB' }, handlers);
    await new Promise((resolve) => setTimeout(resolve, 10));

    expect(handlers.started).toHaveBeenCalledOnce();
    expect(handlers.failed).not.toHaveBeenCalled();
  });

  it('reports a failure and releases the audio when the browser refuses to play it', async () => {
    process.env.NEXT_PUBLIC_HOSTED_VOICE_ENDPOINT = 'https://tts.example.com/synthesize';
    process.env.NEXT_PUBLIC_HOSTED_VOICE_AGREEMENT = 'Executed voice-processing agreement';
    globalThis.fetch = vi.fn().mockResolvedValue({
      ok: true,
      blob: () => Promise.resolve(new Blob(['audio data'], { type: 'audio/mpeg' })),
    });
    const pause = vi.fn();
    const revokeObjectURL = vi.spyOn(URL, 'revokeObjectURL');
    revokeObjectURL.mockClear();
    globalThis.Audio = class {
      play = vi.fn().mockRejectedValue(new Error('NotAllowedError'));
      pause = pause;
      src = '';
      onended = null;
      onerror = null;
    } as unknown as typeof Audio;
    const handlers: PlaybackHandlers = { started: vi.fn(), finished: vi.fn(), failed: vi.fn() };

    createPortalHostedSynthesiser()!.play({ text: 'Hello', language: 'en-GB' }, handlers);
    await new Promise((resolve) => setTimeout(resolve, 10));

    expect(handlers.failed).toHaveBeenCalledOnce();
    expect(handlers.started).not.toHaveBeenCalled();
    expect(pause).toHaveBeenCalledOnce();
    expect(revokeObjectURL).toHaveBeenCalledOnce();
  });

  it('plays nothing and reports nothing when stopped before the audio arrives', async () => {
    process.env.NEXT_PUBLIC_HOSTED_VOICE_ENDPOINT = 'https://tts.example.com/synthesize';
    process.env.NEXT_PUBLIC_HOSTED_VOICE_AGREEMENT = 'Executed voice-processing agreement';
    let deliver: (blob: Blob) => void = () => undefined;
    globalThis.fetch = vi.fn().mockResolvedValue({
      ok: true,
      blob: () =>
        new Promise<Blob>((resolve) => {
          deliver = resolve;
        }),
    });
    const created = vi.fn();
    globalThis.Audio = class {
      play = vi.fn().mockResolvedValue(undefined);
      pause = vi.fn();
      src = '';
      onended = null;
      onerror = null;

      constructor() {
        created();
      }
    } as unknown as typeof Audio;
    const handlers: PlaybackHandlers = { started: vi.fn(), finished: vi.fn(), failed: vi.fn() };

    const playback = createPortalHostedSynthesiser()!.play(
      { text: 'Hello', language: 'en-GB' },
      handlers
    );
    await new Promise((resolve) => setTimeout(resolve, 10));
    playback.stop();
    deliver(new Blob(['audio data'], { type: 'audio/mpeg' }));
    await new Promise((resolve) => setTimeout(resolve, 10));

    expect(created).not.toHaveBeenCalled();
    expect(handlers.started).not.toHaveBeenCalled();
    expect(handlers.failed).not.toHaveBeenCalled();
  });

  it('does not report the aborted request as a failure once stopped', async () => {
    process.env.NEXT_PUBLIC_HOSTED_VOICE_ENDPOINT = 'https://tts.example.com/synthesize';
    process.env.NEXT_PUBLIC_HOSTED_VOICE_AGREEMENT = 'Executed voice-processing agreement';
    globalThis.fetch = vi.fn(
      (_url: string, init: RequestInit) =>
        new Promise((_resolve, reject) => {
          init.signal?.addEventListener('abort', () => {
            reject(new DOMException('Aborted', 'AbortError'));
          });
        })
    ) as unknown as typeof fetch;
    const handlers: PlaybackHandlers = { started: vi.fn(), finished: vi.fn(), failed: vi.fn() };

    const playback = createPortalHostedSynthesiser()!.play(
      { text: 'Hello', language: 'en-GB' },
      handlers
    );
    playback.stop();
    await new Promise((resolve) => setTimeout(resolve, 10));

    expect(handlers.failed).not.toHaveBeenCalled();
    expect(handlers.started).not.toHaveBeenCalled();
  });
});

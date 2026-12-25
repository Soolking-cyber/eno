import { plugin } from 'bun'

/** `server-only` exists only inside Next's bundler; the worker is a server without one. */
plugin({ name: 'server-only', setup: (build) => { build.module('server-only', () => ({ exports: {}, loader: 'object' })) } })

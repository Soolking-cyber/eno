import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'

/** eno.vn/pins/…: Pinterest's two feeds, the LinkedIn one that Zapier reads, their pictures, and nothing else of the app that makes them (infra/vn-node/nginx/eno.conf). */
const CONF = readFileSync(join(__dirname, '../../infra/vn-node/nginx/eno.conf'), 'utf8')
const [, src, body] = CONF.match(/location ~ "(\^\/pins[^"]*)" \{\n([\s\S]*?)\n {2}\}/)!

describe('eno.vn/pins', () => {
  it.each(['/pins/en.xml', '/pins/vi.xml', '/pins/linkedin.xml', `/pins/${'a1'.repeat(16)}.jpg`])('passes %s on', (p) => expect(new RegExp(src).test(p)).toBe(true))

  it.each(['/pins', '/pins/', '/pins/fr.xml', '/pins/linkedin', '/pins/linkedin.xml/x', '/pins/en.xml/x', '/pins/enxxml', '/x/pins/en.xml', `/pins/${'a1'.repeat(16)}.json`, `/pins/${'a1'.repeat(15)}.jpg`, '/pins/../api/overview'])(
    'leaves %s to the site', (p) => expect(new RegExp(src).test(p)).toBe(false))

  it('asks for the matched name only, with no header or body of the visitor, and only reads', () => {
    expect(body).toContain('proxy_pass http://127.0.0.1:4321/pins/$1;')
    expect(body).toContain('proxy_pass_request_headers off;')
    expect(body).toContain('proxy_pass_request_body off;')
    expect(body).toContain('limit_except GET { deny all; }')
  })

  it('is in the eno.vn server only', () => {
    expect(CONF.split('127.0.0.1:4321').length - 1).toBe(2) // the address asked and its Host
    const start = CONF.indexOf('server_name eno.vn www.eno.vn;')
    expect(CONF.slice(start, CONF.indexOf('\n}', start))).toContain('/pins/$1')
  })
})

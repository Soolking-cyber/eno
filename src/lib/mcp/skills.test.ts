import { describe, expect, it, vi } from 'vitest'
import { createHash } from 'node:crypto'

vi.mock('server-only', () => ({}))

import { getSkill, listSkills, readSkill, skillResourceList } from './skills'
import { allToolDescriptors } from './all-tools'

/**
 * The Skills extension's MUSTs (skills.extensions.modelcontextprotocol.io/specification/beta/skills) and this server's own
 * rule: a skill only cites what a tool states. Both addresses' views (ads on and off) are checked.
 */
const ALL = { ads: true }
const NO_ADS = { ads: false }
const AD_BUYING = ['get_ad_offer', 'promote_listing', 'create_ad']

const textOf = (uri: string, s = ALL) => readSkill(uri, s)!.contents[0].text

describe('skills over MCP', () => {
  it('names follow the Agent Skills rules and end the URI; the description says what and when', () => {
    for (const e of listSkills(ALL)) {
      const { name, description } = e.frontmatter
      expect(name).toMatch(/^[a-z0-9]+(-[a-z0-9]+)*$/)
      expect(name.length).toBeLessThanOrEqual(64)
      expect(description.length).toBeGreaterThan(40)
      expect(description.length).toBeLessThanOrEqual(1024)
      expect(description).toMatch(/Use when /)
      expect(e.uri).toBe(`skill://eno/${name}/SKILL.md`)
    }
  })

  // A YAML block of `key: value` lines, each value plain or double-quoted (a JSON string is a YAML double-quoted scalar).
  // js-yaml is only a transitive dependency here, so the form the generator writes is parsed directly.
  const frontmatterOf = (block: string) => Object.fromEntries(block.split('\n').map((line) => {
    const m = /^([a-z][a-z-]*): (.*)$/.exec(line)
    if (!m) throw new Error(`not a frontmatter line: ${line}`)
    return [m[1], m[2].startsWith('"') ? JSON.parse(m[2]) : m[2]]
  }))

  it('the entry frontmatter IS the SKILL.md frontmatter (spec MUST), parsed back from the file', () => {
    for (const e of listSkills(ALL)) {
      const text = textOf(e.uri)
      const m = /^---\n([\s\S]*?)\n---\n/.exec(text)
      expect(m).not.toBeNull()
      expect(frontmatterOf(m![1])).toEqual(e.frontmatter)
    }
  })

  it('resources is the complete manifest: SKILL.md once, with the sha256 and byte size of what resources/read returns', () => {
    for (const e of listSkills(ALL)) {
      expect(e.resources).toHaveLength(1)
      const [r] = e.resources
      expect(r.uri).toBe(e.uri)
      const bytes = Buffer.from(textOf(e.uri), 'utf8')
      expect(r.size).toBe(bytes.length)
      expect(r.digest).toBe(`sha256:${createHash('sha256').update(bytes).digest('hex')}`)
      expect(r.digest).toMatch(/^sha256:[0-9a-f]{64}$/)
      expect(r.size).toBeLessThan(16 * 1024 * 1024)
    }
  })

  it('every snake_case word a skill uses is in the tool list (a tool, a field or a refusal code a tool states)', () => {
    const tools = JSON.stringify(allToolDescriptors())
    for (const e of listSkills(ALL)) {
      const words = new Set(textOf(e.uri).match(/\b[a-z0-9]+(?:_[a-z0-9]+)+\b/g) ?? [])
      for (const w of words) expect(tools.includes(w), `${e.frontmatter.name}: ${w}`).toBe(true)
    }
  })

  it('an address without the ad tools serves no skill that names them, at every entry point', () => {
    const adSkills = listSkills(ALL).filter((e) => !listSkills(NO_ADS).some((x) => x.uri === e.uri))
    expect(adSkills.map((e) => e.frontmatter.name)).toEqual(['promote-a-listing'])
    for (const e of listSkills(NO_ADS)) {
      for (const tool of AD_BUYING) expect(textOf(e.uri, NO_ADS).includes(tool), `${e.frontmatter.name}: ${tool}`).toBe(false)
    }
    const hidden = adSkills[0].uri
    expect(getSkill(hidden, NO_ADS)).toBeNull()
    expect(readSkill(hidden, NO_ADS)).toBeNull()
    expect(skillResourceList(NO_ADS).some((r) => r.uri === hidden)).toBe(false)
    expect(getSkill(hidden, ALL)?.uri).toBe(hidden)
  })

  it('skills/get and resources/read answer only a served SKILL.md URI', () => {
    for (const bad of ['skill://eno/nope/SKILL.md', 'skill://eno/find-a-rental', 42, undefined]) {
      expect(getSkill(bad, ALL)).toBeNull()
      expect(readSkill(bad, ALL)).toBeNull()
    }
  })

  it('resources/list rows carry the frontmatter name and description, as markdown', () => {
    const rows = skillResourceList(ALL)
    expect(rows.map((r) => r.uri)).toEqual(listSkills(ALL).map((e) => e.uri))
    for (const r of rows) {
      const e = getSkill(r.uri, ALL)!
      expect(r).toMatchObject({ name: e.frontmatter.name, description: e.frontmatter.description, mimeType: 'text/markdown', size: e.resources[0].size })
    }
  })
})

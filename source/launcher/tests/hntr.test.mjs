import assert from 'node:assert/strict'
import test from 'node:test'
import {runInNewContext} from 'node:vm'
import {readFileSync} from 'node:fs'
import {launcherScript, statements} from './launcher-source.mjs'

test('HNTR buttons change only the seven launcher switches and save once', () => {
  const presets = JSON.parse(readFileSync(new URL('../src/hntr.json', import.meta.url)))
  const keys = ['hntrAdaptive','hntrMemo','hntrPreload','hntrDirect','hntrSharded','hntrCap','hntrAhead']
  const buttons = []
  const launch = { resolution: '2560x1440', asyncCompute: true }
  const saves = []
  const context = {
    presets, groups: { advanced: [['HNTR · AMD', keys]] }, config: { launch },
    t: text => text, saveConfig: async label => saves.push(label), refreshSettingsViewPreservingFocus() {},
    document: { createElement: () => ({setAttribute(){},append(child){if(child.onclick) buttons.push(child)}}) },
    block: {querySelector: () => ({ closest: () => ({before(){}}) })},
  }
  const fn = statements.find(node => node.name?.text === 'mountHntrPresets')
  runInNewContext(launcherScript(fn.getText() + '\nmountHntrPresets(block)'), context)
  assert.equal(buttons.length, 8)
  for (const button of buttons) {
    button.onclick()
    assert.equal(keys.map(key=>Number(launch[key])).join(''), presets[button.textContent])
    assert.equal(launch.resolution,'2560x1440')
    assert.equal(launch.asyncCompute,true)
  }
  assert.equal(saves.length,8)
})

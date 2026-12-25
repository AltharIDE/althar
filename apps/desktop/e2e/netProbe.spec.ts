import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { test } from '@playwright/test'

import { repository } from '../tests/repository'
import { appKind, expect, launch } from './driver/driver'
import { openFirstProject } from './driver/flows'
import { adapterGoes, otherAdapters } from './driver/system'
import { powershell } from './driver/thisComputer'

test.skip(process.platform !== 'win32', 'Windows’')
const asks = (script: string) => {
  try {
    return powershell(`$ErrorActionPreference = 'Continue'; ${script} | Out-String -Width 200; exit 0`)
  } catch (error) {
    return String(error).slice(0, 500)
  }
}
const nlm = () =>
  asks(
    "$n = [Activator]::CreateInstance([Type]::GetTypeFromCLSID('DCB00C01-570F-4A9B-8D69-199FDBA5723B')); $n.GetConnectivity(); $n.IsConnected",
  )

test('net', async () => {
  console.warn(
    'PROBE',
    asks(
      'Get-NetAdapter | Format-Table Name, InterfaceDescription, Status, ifIndex; Get-NetFirewallProfile | Format-Table Name, Enabled, DefaultOutboundAction; Get-NetConnectionProfile | Format-Table; Get-NetRoute -DestinationPrefix 0.0.0.0/0',
    ),
  )
  console.warn('PROBE nlm', nlm(), JSON.stringify(otherAdapters()))
  const home = mkdtempSync(join(tmpdir(), 'althar-e2e-'))
  const app = await launch(home)
  const offline = app.window.getByRole('status').filter({ hasText: /^Offline$/ })
  try {
    await openFirstProject(app, repository(home))
    for (const name of otherAdapters()) {
      const back = adapterGoes(name)
      console.warn('PROBE', appKind(), 'without', name, nlm(), await offline.count())
      back()
      console.warn('PROBE', appKind(), 'with', name, nlm(), await offline.count())
    }
    await expect(offline).toHaveCount(0)
  } finally {
    await app.close()
  }
})

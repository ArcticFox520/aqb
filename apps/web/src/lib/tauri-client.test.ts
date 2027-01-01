import { beforeEach, describe, expect, it, vi } from 'vitest'

const invokeMock = vi.hoisted(() => vi.fn())

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}))

import { TauriAqbClient } from './tauri-client'

describe('TauriAqbClient', () => {
  beforeEach(() => {
    invokeMock.mockReset()
  })

  it('maps getHealth to the health command', async () => {
    invokeMock.mockResolvedValue({ status: 'ok', version: '0.1.0' })

    const result = await new TauriAqbClient().getHealth()

    expect(invokeMock).toHaveBeenCalledWith('health')
    expect(result).toEqual({ status: 'ok', version: '0.1.0' })
  })

  it('maps getInfo to the app_info command', async () => {
    invokeMock.mockResolvedValue({ name: 'AQB Next', version: '0.1.0' })

    await new TauriAqbClient().getInfo()

    expect(invokeMock).toHaveBeenCalledWith('app_info')
  })
})

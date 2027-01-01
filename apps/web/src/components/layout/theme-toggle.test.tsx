import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it } from 'vitest'
import { ThemeToggle } from './theme-toggle'

describe('ThemeToggle', () => {
  beforeEach(() => {
    window.localStorage.clear()
    document.documentElement.className = ''
    document.documentElement.removeAttribute('data-theme')
  })

  it('switches the document theme and persists the choice', async () => {
    const user = userEvent.setup()
    render(<ThemeToggle />)

    await user.click(screen.getByRole('button', { name: '切换到浅色主题' }))

    expect(document.documentElement.dataset.theme).toBe('light')
    expect(window.localStorage.getItem('aqb-next.theme')).toBe('light')
    expect(
      screen.getByRole('button', { name: '切换到深色主题' }),
    ).toBeInTheDocument()
  })
})

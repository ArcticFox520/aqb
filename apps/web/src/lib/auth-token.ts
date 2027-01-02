const TOKEN_STORAGE_KEY = 'aqb-next.lan-token'

export function getAuthToken(): string | null {
  if (typeof window === 'undefined') {
    return null
  }
  try {
    const value = window.localStorage.getItem(TOKEN_STORAGE_KEY)
    if (value === null || value.trim() === '') {
      return null
    }
    return value.trim()
  } catch {
    return null
  }
}

export function setAuthToken(token: string | null): void {
  if (typeof window === 'undefined') {
    return
  }
  try {
    if (token === null || token.trim() === '') {
      window.localStorage.removeItem(TOKEN_STORAGE_KEY)
    } else {
      window.localStorage.setItem(TOKEN_STORAGE_KEY, token.trim())
    }
  } catch {
    // Storage may be unavailable in private/embedded contexts; requests then
    // remain unauthenticated and surface the server's 401 response.
  }
}

export function authHeaders(): Record<string, string> {
  const token = getAuthToken()
  return token === null ? {} : { Authorization: `Bearer ${token}` }
}

import { useState } from 'react'
import { Menu, Sparkles } from 'lucide-react'
import { Outlet, useLocation } from 'react-router-dom'
import { Button } from '@/components/ui/button'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
  SheetTrigger,
} from '@/components/ui/sheet'
import { findNavLabel } from './nav-config'
import { NavList } from './nav-list'
import { ThemeToggle } from './theme-toggle'

function Brand() {
  return (
    <div className="flex items-center gap-2 px-1 py-1">
      <span className="flex size-9 items-center justify-center rounded-xl bg-brand text-brand-foreground">
        <Sparkles className="size-5" />
      </span>
      <div className="min-w-0">
        <p className="truncate text-sm font-semibold tracking-tight">AQB Next</p>
        <p className="truncate text-[11px] text-muted-foreground">
          Local-first question bank
        </p>
      </div>
    </div>
  )
}

function SidebarFooter() {
  return (
    <div className="mt-auto flex items-center justify-between border-t px-2 pt-3 text-[11px] text-muted-foreground">
      <span>Local First</span>
      <span className="rounded-full border px-2 py-0.5">Phase 4</span>
    </div>
  )
}

export function AppShell() {
  const [mobileOpen, setMobileOpen] = useState(false)
  const location = useLocation()

  return (
    <div className="min-h-svh bg-sidebar p-3 text-foreground md:p-4">
      <div className="mx-auto flex min-h-[calc(100svh-1.5rem)] max-w-[1600px] gap-3 md:min-h-[calc(100svh-2rem)] md:gap-4">
        <aside className="hidden w-64 shrink-0 flex-col gap-4 rounded-2xl border bg-card p-3 shadow-sm lg:flex">
          <Brand />
          <nav
            aria-label="主导航"
            className="min-h-0 flex-1 overflow-y-auto pr-1"
          >
            <NavList />
          </nav>
          <SidebarFooter />
        </aside>

        <div className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-2xl border bg-background shadow-sm">
          <header className="flex h-14 shrink-0 items-center justify-between border-b px-4">
            <div className="flex min-w-0 items-center gap-2">
              <Sheet open={mobileOpen} onOpenChange={setMobileOpen}>
                <SheetTrigger
                  render={
                    <Button
                      variant="ghost"
                      size="icon"
                      className="lg:hidden"
                      aria-label="打开导航"
                    />
                  }
                >
                  <Menu />
                </SheetTrigger>
                <SheetContent side="left" className="w-72 gap-0 p-0">
                  <SheetHeader className="border-b">
                    <SheetTitle>AQB Next</SheetTitle>
                    <SheetDescription>
                      Phase 4 资料与 AI · 未实现模块仍会标记
                    </SheetDescription>
                  </SheetHeader>
                  <nav
                    aria-label="移动端主导航"
                    className="min-h-0 flex-1 overflow-y-auto p-3"
                  >
                    <NavList onNavigate={() => setMobileOpen(false)} />
                  </nav>
                </SheetContent>
              </Sheet>
              <div className="min-w-0">
                <p className="truncate text-sm font-medium">
                  {findNavLabel(location.pathname)}
                </p>
                <p className="truncate text-[11px] text-muted-foreground">
                  桌面与服务器共用 Rust Application
                </p>
              </div>
            </div>
            <ThemeToggle />
          </header>
          <main className="min-h-0 flex-1 overflow-y-auto p-4 md:p-6">
            <Outlet />
          </main>
        </div>
      </div>
    </div>
  )
}

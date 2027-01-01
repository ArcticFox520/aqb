import { NavLink } from 'react-router-dom'
import { Badge } from '@/components/ui/badge'
import { NAV_GROUPS } from './nav-config'

export function NavList({ onNavigate }: { onNavigate?: () => void }) {
  return (
    <div className="flex flex-col gap-4">
      {NAV_GROUPS.map((group) => (
        <div key={group.label} className="flex flex-col gap-1">
          <p className="px-2 text-[10px] font-medium tracking-[0.18em] text-muted-foreground uppercase">
            {group.label}
          </p>
          {group.items.map((item) => {
            const Icon = item.icon
            if (item.status === 'ready' && item.to) {
              return (
                <NavLink
                  key={item.id}
                  to={item.to}
                  end={item.to === '/'}
                  onClick={onNavigate}
                  className={({ isActive }) =>
                    [
                      'flex items-center gap-2 rounded-lg px-2 py-2 text-sm transition-colors',
                      isActive
                        ? 'bg-sidebar-accent text-sidebar-accent-foreground'
                        : 'text-sidebar-foreground/75 hover:bg-sidebar-accent/60 hover:text-sidebar-accent-foreground',
                    ].join(' ')
                  }
                >
                  <Icon className="size-4 shrink-0" />
                  <span className="min-w-0 flex-1 truncate">{item.label}</span>
                </NavLink>
              )
            }
            return (
              <div
                key={item.id}
                aria-disabled="true"
                title={`${item.description} · ${item.phase} 实现`}
                className="flex cursor-not-allowed items-center gap-2 rounded-lg px-2 py-2 text-sm text-sidebar-foreground/40"
              >
                <Icon className="size-4 shrink-0" />
                <span className="min-w-0 flex-1 truncate">{item.label}</span>
                <Badge variant="outline" className="h-4 px-1 text-[9px]">
                  未实现
                </Badge>
              </div>
            )
          })}
        </div>
      ))}
    </div>
  )
}

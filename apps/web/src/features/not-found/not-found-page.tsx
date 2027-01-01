import { Link } from 'react-router-dom'
import { Button } from '@/components/ui/button'

export function NotFoundPage() {
  return (
    <div className="mx-auto flex max-w-xl flex-col items-start gap-4 py-12">
      <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
        404
      </p>
      <h1 className="text-3xl font-semibold tracking-tight">页面不存在</h1>
      <p className="text-sm leading-6 text-muted-foreground">
        这个地址还没有对应模块。请从导航进入题库核心页面，或返回总览。
      </p>
      <Button nativeButton={false} render={<Link to="/" />}>
        返回总览
      </Button>
    </div>
  )
}

import { Button } from '@nerdstep/medina/ui/button'
import type { LucideIcon } from 'lucide-react'
import type { ComponentProps } from 'react'

import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { cn } from '@/lib/utils'

/** Says what it does when it's pointed at or has the focus. */
export function IconButton({
  icon: Icon,
  label,
  solid = false,
  className,
  ...props
}: { icon: LucideIcon; label: string; solid?: boolean } & ComponentProps<typeof Button>) {
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Button
            variant="ghost"
            size="icon"
            aria-label={label}
            className={cn('text-muted-foreground', className)}
            {...props}
          >
            <Icon className={solid ? 'fill-current' : ''} />
          </Button>
        }
      />
      <TooltipContent side="bottom" sideOffset={6} className="px-2 py-1 text-xs">
        {label}
      </TooltipContent>
    </Tooltip>
  )
}

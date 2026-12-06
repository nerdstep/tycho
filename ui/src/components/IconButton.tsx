import { Button } from '@nerdstep/medina/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@nerdstep/medina/ui/tooltip'
import type { LucideIcon } from 'lucide-react'
import { createContext, type ComponentProps, use } from 'react'

import { cn } from '@/lib/utils'

/**
 * Whether what's inside is on the star field, which is a night sky in light too. A tooltip is
 * drawn outside of it, at the end of the page, so it has to be told to be dark.
 */
export const Night = createContext(false)

/** Says what it does when it's pointed at or has the focus. */
export function IconButton({
  icon: Icon,
  label,
  solid = false,
  className,
  ...props
}: { icon: LucideIcon; label: string; solid?: boolean } & ComponentProps<typeof Button>) {
  const night = use(Night)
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
      <TooltipContent
        side="bottom"
        sideOffset={6}
        className={cn('px-2 py-1 text-xs', night && 'dark')}
      >
        {label}
      </TooltipContent>
    </Tooltip>
  )
}

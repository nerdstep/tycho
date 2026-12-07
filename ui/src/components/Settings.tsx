import { ColorSchemeMenu } from '@nerdstep/medina/shell/color-scheme-menu'
import { Button } from '@nerdstep/medina/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuTrigger,
} from '@nerdstep/medina/ui/dropdown-menu'
import { Settings as Icon } from 'lucide-react'

/** The few settings Tycho has: for now, only the theme, as in the other apps. */
export function Settings() {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          <Button variant="outline" aria-label="Settings" className="size-10">
            <Icon className="size-4.5" />
          </Button>
        }
      />
      <DropdownMenuContent align="end" className="w-auto min-w-40">
        <ColorSchemeMenu />
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

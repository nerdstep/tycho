import { ColorSchemeMenu } from '@nerdstep/medina/shell/color-scheme-menu'
import { AutoUpdateItem, CheckForUpdatesItem } from '@nerdstep/medina/shell/settings-items'
import { Button } from '@nerdstep/medina/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@nerdstep/medina/ui/dropdown-menu'
import { Settings as Icon } from 'lucide-react'
import { useEffect, useState } from 'react'

import { api, type Updates } from '@/api'

/** The few settings Tycho has, the theme and updates, and quitting, as in the other apps. */
export function Settings({
  updates,
  onUpdates,
  onError,
}: {
  updates: Updates | null
  /** Something about them may have changed. */
  onUpdates: () => Promise<void>
  onError: (e: string) => void
}) {
  const [version, setVersion] = useState('')
  useEffect(() => {
    void api.version().then(setVersion, () => {})
  }, [])

  // Undefined if it failed, which is shown like any other failure.
  const check = async () => {
    try {
      const ready = await api.checkForUpdates()
      void onUpdates()
      return ready !== null
    } catch (e) {
      onError(String(e))
      return undefined
    }
  }

  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          <Button variant="outline" aria-label="Settings" className="size-10">
            <Icon className="size-4.5" />
          </Button>
        }
      />
      <DropdownMenuContent align="end" className="w-52">
        <ColorSchemeMenu />
        {/* A copy that wasn't installed can't update itself. */}
        {updates !== null && updates.auto !== null && (
          <>
            <DropdownMenuSeparator />
            <AutoUpdateItem
              checked={updates.auto}
              onChange={(on) =>
                void api.setAutoUpdates(on).then(onUpdates, (e: unknown) => onError(String(e)))
              }
            />
            <CheckForUpdatesItem onCheck={check} />
          </>
        )}
        <DropdownMenuSeparator />
        {/* As in ROCI and Tightbeam: the way out, with which Tycho it is. */}
        <DropdownMenuItem onClick={() => void api.quit().catch((e: unknown) => onError(String(e)))}>
          Quit Tycho
          <span className="ml-auto text-xs text-muted-foreground">{version}</span>
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

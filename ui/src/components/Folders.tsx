import { Button } from '@nerdstep/medina/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@nerdstep/medina/ui/dropdown-menu'
import { FolderPlus, FolderSearch, Folders as Icon, RefreshCw, Trash2 } from 'lucide-react'
import { useEffect, useState } from 'react'

import { api, type Scan } from '@/api'
import { number } from '@/lib/format'
import { useRun } from '@/lib/state'

/** Where the music comes from. */
export function Folders({
  folders,
  isScanning,
  onChange,
  onScan,
}: {
  folders: string[]
  isScanning: boolean
  onChange: () => void
  /** When someone asks for music to be looked for. */
  onScan: () => void
}) {
  const run = useRun()
  const add = async () => {
    const folder = await api.chooseFolder()
    if (folder === null) return
    onScan()
    await api.addFolder(folder)
    onChange()
  }
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          <Button variant="outline" aria-label="Folders" className="size-10">
            <Icon className="size-4.5" />
          </Button>
        }
      />
      <DropdownMenuContent align="end" className="w-auto max-w-96 min-w-56">
        <DropdownMenuItem
          disabled={isScanning}
          onClick={() => {
            onScan()
            run(api.lookForChanges)
          }}
        >
          <RefreshCw />
          Look for new music
        </DropdownMenuItem>
        <DropdownMenuItem onClick={() => run(add)}>
          <FolderPlus />
          Add a folder…
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <p className="px-1.5 py-1 text-xs text-muted-foreground">Remove from the library</p>
        {folders.map((folder) => (
          <DropdownMenuItem
            key={folder}
            onClick={() => run(() => api.forgetFolder(folder).then(onChange))}
          >
            <Trash2 />
            <span className="truncate">{folder}</span>
          </DropdownMenuItem>
        ))}
        <p className="px-1.5 pt-1 pb-1.5 text-xs text-muted-foreground">
          Your files and history stay.
        </p>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

/** Instead of the library, while there's none. */
export function Welcome({
  scan,
  onAdded,
  onScan,
}: {
  scan: Scan
  onAdded: () => void
  /** When someone asks for music to be looked for. */
  onScan: () => void
}) {
  const run = useRun()
  const [suggested, setSuggested] = useState<string | null>(null)
  useEffect(() => {
    void api.suggestFolder().then(setSuggested)
  }, [])
  const add = (folder: string) => {
    onScan()
    run(() => api.addFolder(folder).then(onAdded))
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-5 p-8 text-center">
      {scan.running ? (
        <>
          <h1 className="text-xl">Reading your music</h1>
          <Reading running={scan.running} />
        </>
      ) : (
        <>
          <div>
            <h1 className="mb-1 text-xl">Where’s your music?</h1>
            <p className="max-w-96 text-balance text-muted-foreground">
              Tycho only reads it. It never changes, moves or deletes a file.
            </p>
          </div>
          <div className="flex flex-wrap justify-center gap-2">
            {suggested !== null && (
              <Button size="lg" className="px-3.5" onClick={() => add(suggested)}>
                Use {suggested}
              </Button>
            )}
            <Button
              size="lg"
              variant={suggested === null ? 'default' : 'outline'}
              className="px-3.5"
              onClick={() =>
                run(async () => {
                  const folder = await api.chooseFolder()
                  if (folder !== null) add(folder)
                })
              }
            >
              <FolderSearch />
              Choose a folder…
            </Button>
          </div>
        </>
      )}
    </div>
  )
}

export function Reading({ running: [done, all] }: { running: [number, number] }) {
  return (
    <div className="flex w-full max-w-72 flex-col gap-1.5">
      <progress
        value={done}
        max={Math.max(1, all)}
        aria-label="Reading your music"
        className="h-1.5 w-full appearance-none overflow-hidden rounded-full [&::-webkit-progress-bar]:bg-(--data-track) [&::-webkit-progress-value]:bg-data"
      />
      <span className="text-[13px] text-muted-foreground tabular-nums">
        {number(done)} of {number(all)} files
      </span>
    </div>
  )
}

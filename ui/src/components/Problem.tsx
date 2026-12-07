import { Button } from '@nerdstep/medina/ui/button'
import { FolderOpen, TriangleAlert, X } from 'lucide-react'
import { useEffect } from 'react'

import { api, type Failed } from '@/api'
import { Alert, AlertAction, AlertDescription } from '@/components/ui/alert'
import { count } from '@/lib/format'
import { useRun } from '@/lib/state'

import { IconButton } from './IconButton'

/** Says what went wrong, until someone has seen it. */
export function Problem({
  text,
  file,
  onSeen,
  className,
}: {
  text: string
  /** The file that it's about. */
  file?: string | null
  onSeen: () => void
  className?: string
}) {
  return (
    <div className={className}>
      <Alert variant="warning" className="max-w-2xl py-2.5 pl-3 text-[15px]">
        <TriangleAlert />
        <AlertDescription className="text-[15px] break-words text-pretty select-text">
          {text}
          {file && <ShowFile path={file} className="mt-1.5" />}
        </AlertDescription>
        <AlertAction className="top-1.5 right-1.5">
          <IconButton icon={X} label="Got it" size="icon-sm" onClick={onSeen} />
        </AlertAction>
      </Alert>
    </div>
  )
}

/** The files that a scan couldn't read. Tycho deletes nothing, but it can show where they are. */
export function FailedFiles({
  files,
  onSeen,
  className,
}: {
  files: Failed[]
  onSeen: () => void
  className?: string
}) {
  // Someone may come back from deleting one.
  useEffect(() => {
    const look = () => void api.lookForChanges()
    window.addEventListener('focus', look)
    return () => window.removeEventListener('focus', look)
  }, [])

  return (
    <section role="alert" className={className}>
      <header className="flex items-start gap-2">
        <p className="min-w-0 flex-1 py-1 text-warning">
          {count(files.length, 'file')} couldn’t be read.
        </p>
        <IconButton icon={X} label="Got it" size="icon-sm" onClick={onSeen} />
      </header>
      <ul className="max-h-44 overflow-y-auto">
        {files.map(({ path, name, folder, why }) => (
          <li key={path} className="flex items-center gap-3 py-1">
            <div className="min-w-0 flex-1 select-text">
              <p className="truncate">
                {name}
                <span className="ml-2 text-[13px] text-muted-foreground">{why}</span>
              </p>
              <p className="truncate text-[13px] text-muted-foreground" title={folder}>
                {folder}
              </p>
            </div>
            <ShowFile path={path} />
          </li>
        ))}
      </ul>
    </section>
  )
}

function ShowFile({ path, className }: { path: string; className?: string }) {
  const run = useRun()
  return (
    <Button
      variant="outline"
      size="sm"
      className={className}
      onClick={() => run(() => api.showFile(path))}
    >
      <FolderOpen />
      Show in folder
    </Button>
  )
}

import { startColorScheme } from '@nerdstep/medina/lib/color-scheme'
import { TooltipProvider } from '@nerdstep/medina/ui/tooltip'
import { setTheme } from '@tauri-apps/api/app'
import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'

import { App } from './App'

import './styles.css'

// Light, dark, or as the system has it. The title bar follows too.
startColorScheme((scheme) => void setTheme(scheme === 'system' ? null : scheme))

createRoot(document.getElementById('app')!).render(
  <StrictMode>
    <TooltipProvider>
      <App />
    </TooltipProvider>
  </StrictMode>,
)

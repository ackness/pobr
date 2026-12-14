import type { ComponentProps } from "react"
import * as CollapsiblePrimitive from "@ui-sdk/react/collapsible"
import { cn } from "cn"

function Collapsible({
  ...props
}: ComponentProps<typeof CollapsiblePrimitive.Collapsible>) {
  return <CollapsiblePrimitive.Collapsible {...props} />
}

function CollapsibleTrigger({
  className,
  ...props
}: Omit<ComponentProps<typeof CollapsiblePrimitive.CollapsibleTrigger>, "className"> & {
  className?: string
}) {
  return (
    <CollapsiblePrimitive.CollapsibleTrigger
      className={cn(className)}
      {...props}
    />
  )
}

function CollapsiblePanel({
  className,
  ...props
}: Omit<ComponentProps<typeof CollapsiblePrimitive.CollapsiblePanel>, "className"> & {
  className?: string
}) {
  return (
    <CollapsiblePrimitive.CollapsiblePanel
      className={cn(className)}
      {...props}
    />
  )
}

export { Collapsible, CollapsiblePanel, CollapsibleTrigger }

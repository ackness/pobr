import type { ComponentProps } from "react";
import { Switch as SdkSwitch, SwitchThumb } from "@ui-sdk/react/switch";

export function Switch(props: ComponentProps<typeof SdkSwitch>) {
  return (
    <SdkSwitch {...props}>
      <SwitchThumb />
    </SdkSwitch>
  );
}

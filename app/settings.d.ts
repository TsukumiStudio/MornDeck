type Notifications = { notifyAsk: boolean; notifyDone: boolean };
export function openSettings(
  call: (change?: {
    field: keyof Notifications;
    value: boolean;
  }) => Promise<Notifications>,
  language: string,
): Promise<void>;

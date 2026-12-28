<script lang="ts" module>
  // Ícones de traço simples (24x24). Strings constantes do próprio app.
  const PATHS = {
    chat: 'M5 18l-1 3 4-2h9a3 3 0 003-3V7a3 3 0 00-3-3H7a3 3 0 00-3 3v9',
    user: 'M12 12a4 4 0 100-8 4 4 0 000 8zM4 21a8 8 0 0116 0',
    cal: 'M6 5h12a2 2 0 012 2v11a2 2 0 01-2 2H6a2 2 0 01-2-2V7a2 2 0 012-2zM4 10h16M9 3v4M15 3v4',
    fold: 'M3 7a2 2 0 012-2h4l2 2h8a2 2 0 012 2v8a2 2 0 01-2 2H5a2 2 0 01-2-2z',
    gear: 'M12 15a3 3 0 100-6 3 3 0 000 6zM12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M4.9 19.1L7 17M17 7l2.1-2.1',
    plus: 'M12 5v14M5 12h14',
    pin: 'M9 4h6l-1 6 4 3H6l4-3zM12 13v7',
    more: 'M5 12h.01M12 12h.01M19 12h.01',
    menu: 'M4 6h16M4 12h16M4 18h16',
    back: 'M15 5l-7 7 7 7',
    reply: 'M9 7l-5 5 5 5M4 12h10a6 6 0 016 6',
    panel: 'M5 4h14a2 2 0 012 2v12a2 2 0 01-2 2H5a2 2 0 01-2-2V6a2 2 0 012-2zM15 4v16',
    search: 'M11 17a6 6 0 100-12 6 6 0 000 12zM20 20l-4.5-4.5',
    file: 'M7 3h7l5 5v11a2 2 0 01-2 2H7a2 2 0 01-2-2V5a2 2 0 012-2zM14 3v5h5',
    side: 'M5 4h14a2 2 0 012 2v12a2 2 0 01-2 2H5a2 2 0 01-2-2V6a2 2 0 012-2zM9 4v16',
    check: 'M5 12l4 4 10-10',
    select: 'M9 6h11M9 12h11M9 18h11M3.500 6l1 1 2-2M3.500 12l1 1 2-2M3.500 18l1 1 2-2',
    unread: 'M4 7h10M4 7v11h16v-7M4 7.500l8 6 3-2.200M19 7.500a2 2 0 100-4 2 2 0 000 4z',
    archive: 'M4 5h16v4H4zM6 9v10h12V9M10 13h4',
    clip: 'M20 11.5l-8.2 8.2a5 5 0 01-7-7L13 4.5a3.3 3.3 0 014.7 4.7l-8.2 8.2a1.7 1.7 0 01-2.4-2.4l7.5-7.5',
    grow: 'M14 4h6v6M10 20H4v-6M20 4l-7 7M4 20l7-7',
    shrink: 'M4 14h6v6M20 10h-6V4M10 14l-7 7M14 10l7-7',
    left: 'M15 6l-6 6 6 6',
    right: 'M9 6l6 6-6 6',
    down: 'M6 9l6 6 6-6',
    x: 'M6 6l12 12M18 6L6 18',
    mail: 'M4 6h16v12H4zM4 7l8 6 8-6',
    theme: 'M12 3a9 9 0 100 18zM12 3a9 9 0 010 18',
    disk: 'M4 6c0-4 16-4 16 0v12c0 4-16 4-16 0zM4 6c0 4 16 4 16 0M4 12c0 4 16 4 16 0',
    shield: 'M12 3l7.5 2.8v5.4c0 4.6-3.1 8-7.5 9.8-4.4-1.8-7.5-5.2-7.5-9.8V5.8zM8.8 12l2.3 2.3 4.2-4.6',
    lock: 'M6 11h12v9H6zM8 11V8a4 4 0 018 0v3',
    info: 'M12 21a9 9 0 100-18 9 9 0 000 18zM12 11v5M12 8h.01',
    filter: 'M4 5h16l-6.200 7.500V19l-3.600-2v-4.500z',
    star: 'M12 4l2.500 5.100 5.600.800-4.100 3.900 1 5.600-5-2.700-5 2.700 1-5.600-4.100-3.900 5.600-.800z',
    trash: 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5',
    flag: 'M6 21V4h11l-2 4 2 4H6',
    save: 'M12 4v11M7 11l5 5 5-5M5 20h14',
    bell: 'M6 16v-5a6 6 0 0112 0v5l2 2H4zM10 21h4',
    phone: 'M6 3h3l2 5-2.500 1.500a11 11 0 006 6L16 13l5 2v3a3 3 0 01-3 3A15 15 0 013 6a3 3 0 013-3z',
    globe: 'M12 21a9 9 0 100-18 9 9 0 000 18zM3 12h18M12 3c5 5 5 13 0 18M12 3c-5 5-5 13 0 18',
    copy: 'M9 9h11v11H9zM15 9V4H4v11h5',
    up: 'M6 15l6-6 6 6',
    ext: 'M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 01-1 1H5a1 1 0 01-1-1V7a1 1 0 011-1h5',
    sync: 'M20 11a8 8 0 00-14.9-4M4 3v4h4M4 13a8 8 0 0014.9 4M20 21v-4h-4',
  } as const;

  export type IconName = keyof typeof PATHS;
</script>

<script lang="ts">
  let { name, size = 19 }: { name: IconName; size?: number } = $props();
</script>

<svg
  viewBox="0 0 24 24"
  width={size}
  height={size}
  fill="none"
  stroke="currentColor"
  stroke-width="1.7"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"><path d={PATHS[name]} /></svg>

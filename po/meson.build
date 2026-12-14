if get_option('app')
  i18n.gettext(
    gettext_package,
    preset: 'glib',
    args: ['--keyword=ngettext:1,2', '--from-code=UTF-8'],
  )
endif
# the extension ships on its own, next to a packaged or a flatpak'ed app
if get_option('nautilus')
  i18n.gettext(
    gettext_package + '-nautilus',
    preset: 'glib',
    args: ['--from-code=UTF-8'],
  )
endif

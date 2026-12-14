nautilus_dep = dependency('libnautilus-extension-4')

shared_module(
  'rabisco-nautilus',
  'rabisco-nautilus.c',
  dependencies: [nautilus_dep, dependency('gio-unix-2.0'), dependency('gtk4')],
  c_args: [
    '-DAPP_ID="@0@"'.format(app_id),
    '-DGETTEXT_PACKAGE="@0@-nautilus"'.format(gettext_package),
    '-DLOCALEDIR="@0@"'.format(localedir),
  ],
  install: true,
  install_dir: get_option('nautilus_extension_dir') != '' ? get_option('nautilus_extension_dir') : nautilus_dep.get_variable('extensiondir'),
)

project(
  'rabisco',
  version: '0.8.1',
  license: 'MIT',
  meson_version: '>= 1.4',
)

app_id = 'io.github.oyogi.Rabisco'
gettext_package = meson.project_name()
bindir = get_option('prefix') / get_option('bindir')
datadir = get_option('prefix') / get_option('datadir')
localedir = get_option('prefix') / get_option('localedir')

gnome = import('gnome')
i18n = import('i18n')

subdir('po')
subdir('data')

# cargo builds the app, which also runs the command line. meson only drives and installs it.
custom_target(
  'cargo-build',
  build_by_default: true,
  build_always_stale: true,
  console: true,
  output: ['rabisco'],
  install: true,
  install_dir: bindir,
  env: {'RABISCO_APP_ID': app_id, 'RABISCO_LOCALEDIR': localedir},
  command: [
    find_program('build-aux/cargo-build.sh'),
    meson.project_source_root(),
    meson.project_build_root() / 'target',
    '@OUTDIR@',
    get_option('profile'),
  ],
)

if get_option('model') != ''
  # The model NOTICE describes the changes to SigLIP 2. Include its full
  # licence alongside the application's licence in offline installations.
  install_data('LICENSES/Apache-2.0.txt', install_dir: datadir / 'licenses' / app_id / 'rabisco')
  install_subdir(
    get_option('model'),
    install_dir: datadir / 'rabisco' / 'models',
    strip_directory: false,
  )
endif

gnome.post_install(
  glib_compile_schemas: true,
  gtk_update_icon_cache: true,
  update_desktop_database: true,
)

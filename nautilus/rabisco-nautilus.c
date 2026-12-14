/* rabisco for gnome files: "find similar pictures" on a picture, "search by
 * sketch…" on a folder. it only hands the file to rabisco; nothing heavy is
 * ever loaded into gnome files.
 *
 * SPDX-License-Identifier: MIT
 */

#define _POSIX_C_SOURCE 200809L

#include <fcntl.h>
#include <gio/gdesktopappinfo.h>
#include <gio/gunixfdlist.h>
#include <glib/gi18n-lib.h>
#include <gtk/gtk.h>
#include <nautilus-extension.h>
#include <unistd.h>

#define DOCUMENTS "org.freedesktop.portal.Documents"
#define DOCUMENTS_PATH "/org/freedesktop/portal/documents"

/* org.freedesktop.portal.Documents.AddFull */
enum
{
  REUSE_EXISTING = 1 << 0,
  PERSISTENT = 1 << 1,
  AS_NEEDED_BY_APP = 1 << 2,
  DIRECTORY = 1 << 3,
};

#define RABISCO_TYPE_MENU_PROVIDER (rabisco_menu_provider_get_type ())
G_DECLARE_FINAL_TYPE (RabiscoMenuProvider, rabisco_menu_provider, RABISCO, MENU_PROVIDER, GObject)

struct _RabiscoMenuProvider
{
  GObject parent_instance;
};

static void menu_provider_iface_init (NautilusMenuProviderInterface *iface);

G_DEFINE_DYNAMIC_TYPE_EXTENDED (RabiscoMenuProvider, rabisco_menu_provider, G_TYPE_OBJECT, G_TYPE_FLAG_FINAL,
                                G_IMPLEMENT_INTERFACE_DYNAMIC (NAUTILUS_TYPE_MENU_PROVIDER, menu_provider_iface_init))

static GDesktopAppInfo *
rabisco_app (void)
{
  return g_desktop_app_info_new (APP_ID ".desktop");
}

/* gio hands pictures to a flatpak'ed rabisco through the document portal, but
 * not folders: share those read-only ourselves. gio then passes the uri as is. */
static char *
folder_uri (GFile *folder, const char *flatpak_id)
{
  g_autoptr (GDBusConnection) bus = g_bus_get_sync (G_BUS_TYPE_SESSION, NULL, NULL);
  g_autoptr (GUnixFDList) fds = g_unix_fd_list_new ();
  g_autoptr (GVariantBuilder) handles = g_variant_builder_new (G_VARIANT_TYPE ("ah"));
  g_autoptr (GVariant) mount = NULL;
  g_autoptr (GVariant) added = NULL;
  g_autofree char *path = g_file_get_path (folder);
  g_autofree char *base = g_file_get_basename (folder);
  g_autofree const char **ids = NULL;
  const char *read_only[] = { "read", NULL };
  const char *mountpoint;
  g_autofree char *shared = NULL;
  int fd = path != NULL ? open (path, O_RDONLY | O_DIRECTORY | O_CLOEXEC) : -1;

  if (fd < 0 || bus == NULL)
    {
      if (fd >= 0)
        close (fd);
      return g_file_get_uri (folder);
    }
  g_variant_builder_add (handles, "h", g_unix_fd_list_append (fds, fd, NULL));
  close (fd);

  mount = g_dbus_connection_call_sync (bus, DOCUMENTS, DOCUMENTS_PATH, DOCUMENTS, "GetMountPoint", NULL,
                                       G_VARIANT_TYPE ("(ay)"), G_DBUS_CALL_FLAGS_NONE, -1, NULL, NULL);
  added = g_dbus_connection_call_with_unix_fd_list_sync (
      bus, DOCUMENTS, DOCUMENTS_PATH, DOCUMENTS, "AddFull",
      g_variant_new ("(ahus^as)", handles, REUSE_EXISTING | PERSISTENT | AS_NEEDED_BY_APP | DIRECTORY, flatpak_id,
                     read_only),
      G_VARIANT_TYPE ("(asa{sv})"), G_DBUS_CALL_FLAGS_NONE, -1, fds, NULL, NULL, NULL);
  if (mount == NULL || added == NULL)
    return g_file_get_uri (folder);
  g_variant_get (mount, "(^&ay)", &mountpoint);
  g_variant_get (added, "(^a&s@a{sv})", &ids, NULL);
  /* an empty id: the app can read the folder already */
  if (ids[0] == NULL || ids[0][0] == '\0')
    return g_file_get_uri (folder);
  shared = g_build_filename (mountpoint, ids[0], base, NULL);
  return g_filename_to_uri (shared, NULL, NULL);
}

static void
launch (NautilusMenuItem *item, gpointer user_data)
{
  g_autoptr (GDesktopAppInfo) app = rabisco_app ();
  g_autoptr (GAppLaunchContext) context = NULL;
  g_autoptr (GError) error = NULL;
  NautilusFileInfo *info = g_object_get_data (G_OBJECT (item), "rabisco-file");
  g_autoptr (GFile) file = nautilus_file_info_get_location (info);
  g_autofree char *flatpak_id = NULL;
  g_autofree char *uri = NULL;
  GList uris = { NULL, NULL, NULL };
  GdkDisplay *display = gdk_display_get_default ();

  (void) user_data;
  if (app == NULL)
    return;
  flatpak_id = g_desktop_app_info_get_string (app, "X-Flatpak");
  if (flatpak_id != NULL && nautilus_file_info_is_directory (info))
    uri = folder_uri (file, flatpak_id);
  else
    uri = g_file_get_uri (file);
  uris.data = uri;
  /* carries the activation token, so an open window comes to the front */
  if (display != NULL)
    context = G_APP_LAUNCH_CONTEXT (gdk_display_get_app_launch_context (display));
  if (!g_app_info_launch_uris (G_APP_INFO (app), &uris, context, &error))
    g_warning ("rabisco: %s", error->message);
}

static NautilusMenuItem *
menu_item (const char *name, const char *label, NautilusFileInfo *file)
{
  NautilusMenuItem *item = nautilus_menu_item_new (name, label, NULL, NULL);

  g_object_set_data_full (G_OBJECT (item), "rabisco-file", g_object_ref (file), g_object_unref);
  g_signal_connect (item, "activate", G_CALLBACK (launch), NULL);
  return item;
}

static gboolean
is_local_picture (NautilusFileInfo *info)
{
  g_autofree char *mime = nautilus_file_info_get_mime_type (info);
  g_autoptr (GFile) location = nautilus_file_info_get_location (info);

  return mime != NULL && g_str_has_prefix (mime, "image/") && g_file_is_native (location);
}

static GList *
get_file_items (NautilusMenuProvider *provider, GList *files)
{
  g_autoptr (GDesktopAppInfo) app = rabisco_app ();
  NautilusFileInfo *file;

  (void) provider;
  if (app == NULL || files == NULL || files->next != NULL)
    return NULL;

  file = NAUTILUS_FILE_INFO (files->data);
  if (nautilus_file_info_is_directory (file))
    return g_list_append (NULL, menu_item ("Rabisco::SketchIn", _("Search by Sketch…"), file));
  if (is_local_picture (file))
    return g_list_append (NULL, menu_item ("Rabisco::Similar", _("Find Similar Pictures"), file));
  return NULL;
}

static GList *
get_background_items (NautilusMenuProvider *provider, NautilusFileInfo *folder)
{
  g_autoptr (GDesktopAppInfo) app = rabisco_app ();
  g_autoptr (GFile) location = nautilus_file_info_get_location (folder);

  (void) provider;
  if (app == NULL || !g_file_is_native (location))
    return NULL;
  return g_list_append (NULL, menu_item ("Rabisco::SketchHere", _("Search by Sketch…"), folder));
}

static void
menu_provider_iface_init (NautilusMenuProviderInterface *iface)
{
  iface->get_file_items = get_file_items;
  iface->get_background_items = get_background_items;
}

static void
rabisco_menu_provider_class_init (RabiscoMenuProviderClass *klass)
{
  (void) klass;
}

static void
rabisco_menu_provider_class_finalize (RabiscoMenuProviderClass *klass)
{
  (void) klass;
}

static void
rabisco_menu_provider_init (RabiscoMenuProvider *self)
{
  (void) self;
}

void
nautilus_module_initialize (GTypeModule *module)
{
  bindtextdomain (GETTEXT_PACKAGE, LOCALEDIR);
  bind_textdomain_codeset (GETTEXT_PACKAGE, "UTF-8");
  rabisco_menu_provider_register_type (module);
}

void
nautilus_module_shutdown (void)
{
}

void
nautilus_module_list_types (const GType **types, int *num_types)
{
  static GType list[1];

  list[0] = RABISCO_TYPE_MENU_PROVIDER;
  *types = list;
  *num_types = G_N_ELEMENTS (list);
}

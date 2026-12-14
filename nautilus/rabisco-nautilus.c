/* Rabisco for GNOME Files.
 *
 * Adds "Find Similar Pictures" to pictures and "Search by Sketch…" to
 * folders. The extension only hands the selection to Rabisco over D-Bus;
 * nothing heavy is ever loaded into GNOME Files.
 *
 * SPDX-License-Identifier: MIT
 */

#include <gio/gdesktopappinfo.h>
#include <glib/gi18n-lib.h>
#include <nautilus-extension.h>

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

static void
launch (NautilusMenuItem *item, gpointer user_data)
{
  g_autoptr (GDesktopAppInfo) app = rabisco_app ();
  g_autoptr (GError) error = NULL;
  GList *infos = g_object_get_data (G_OBJECT (item), "rabisco-files");
  GList *files = NULL;

  (void) user_data;
  if (app == NULL)
    return;
  for (GList *l = infos; l != NULL; l = l->next)
    files = g_list_prepend (files, nautilus_file_info_get_location (NAUTILUS_FILE_INFO (l->data)));
  files = g_list_reverse (files);

  if (!g_app_info_launch (G_APP_INFO (app), files, NULL, &error))
    g_warning ("Rabisco: %s", error->message);
  g_list_free_full (files, g_object_unref);
}

static NautilusMenuItem *
menu_item (const char *name, const char *label, const char *tip, GList *files)
{
  NautilusMenuItem *item = nautilus_menu_item_new (name, label, tip, NULL);

  g_object_set_data_full (G_OBJECT (item), "rabisco-files", nautilus_file_info_list_copy (files),
                          (GDestroyNotify) nautilus_file_info_list_free);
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
  NautilusFileInfo *first;

  (void) provider;
  if (app == NULL || files == NULL)
    return NULL;

  first = NAUTILUS_FILE_INFO (files->data);
  if (files->next == NULL && nautilus_file_info_is_directory (first))
    return g_list_append (NULL, menu_item ("Rabisco::SketchIn", _("Search by Sketch…"),
                                           _("Find pictures in this folder by drawing them"), files));

  for (GList *l = files; l != NULL; l = l->next)
    if (!is_local_picture (NAUTILUS_FILE_INFO (l->data)))
      return NULL;

  return g_list_append (NULL, menu_item ("Rabisco::Similar", _("Find Similar Pictures"),
                                         _("Search for pictures that look like this one"), files));
}

static GList *
get_background_items (NautilusMenuProvider *provider, NautilusFileInfo *folder)
{
  g_autoptr (GDesktopAppInfo) app = rabisco_app ();
  g_autoptr (GFile) location = nautilus_file_info_get_location (folder);
  GList one = { folder, NULL, NULL };

  (void) provider;
  if (app == NULL || !g_file_is_native (location))
    return NULL;
  return g_list_append (NULL, menu_item ("Rabisco::SketchHere", _("Search by Sketch…"),
                                         _("Find pictures in this folder by drawing them"), &one));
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

/* Entry points looked up by GNOME Files. */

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

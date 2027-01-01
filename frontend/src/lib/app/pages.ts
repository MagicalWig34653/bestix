// Every page of the administration, in the order of the menu: the menu and the router both read this list.
import { BadgePercent, Bot, CalendarDays, ChartColumn, CircleUser, Euro, FileText, House, Mail, Palette, Settings, UserRound, UsersRound } from '@lucide/svelte';
import Account from '../../pages/Account.svelte';
import Assistant from '../../pages/Assistant.svelte';
import CustomerGroups from '../../pages/CustomerGroups.svelte';
import Documents from '../../pages/Documents.svelte';
import Events from '../../pages/Events.svelte';
import Groups from '../../pages/Groups.svelte';
import Invoices from '../../pages/Invoices.svelte';
import Mails from '../../pages/Mails.svelte';
import Overview from '../../pages/Overview.svelte';
import Payments from '../../pages/Payments.svelte';
import People from '../../pages/People.svelte';
import Reports from '../../pages/Reports.svelte';
import SettingsPage from '../../pages/Settings.svelte';
import { app } from './state.svelte';

const everyone = () => true;
const managesUsers = () => app.can('users.manage');

// `tab`: always in the bottom bar on phones; the others are behind "Mehr" there.
// `open`: whether this person may use the page; it is in their menu only then.
export const overview = { route: '/', title: 'Übersicht', icon: House, tab: true, component: Overview, open: everyone };

export const pages = [
  overview,
  { route: '/events', title: 'Veranstaltungen', icon: CalendarDays, tab: true, component: Events, open: () => app.organizer !== null },
  { route: '/reports', title: 'Auswertungen', icon: ChartColumn, tab: false, component: Reports, open: () => app.may('events.view') },
  { route: '/payments', title: 'Zahlungen', icon: Euro, tab: true, component: Payments, open: () => app.may('orders.view') },
  { route: '/invoices', title: 'Rechnungen', icon: FileText, tab: false, component: Invoices, open: () => app.may('orders.view') },
  { route: '/customer-groups', title: 'Kundengruppen', icon: BadgePercent, tab: false, component: CustomerGroups, open: () => app.may('customers.manage') },
  { route: '/mails', title: 'Mails', icon: Mail, tab: false, component: Mails, open: () => app.may('events.manage') },
  { route: '/documents', title: 'Dokumente', icon: Palette, tab: false, component: Documents, open: () => app.may('design.manage') },
  { route: '/people', title: 'Team', icon: UserRound, tab: false, component: People, open: managesUsers },
  { route: '/groups', title: 'Gruppen', icon: UsersRound, tab: false, component: Groups, open: managesUsers },
  { route: '/assistant', title: 'Assistent', icon: Bot, tab: false, component: Assistant, open: everyone },
  { route: '/settings', title: 'Einstellungen', icon: Settings, tab: false, component: SettingsPage, open: () => app.can('settings.manage') },
  { route: '/account', title: 'Mein Konto', icon: CircleUser, tab: false, component: Account, open: everyone },
];

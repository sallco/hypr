import calendar
from datetime import date
from gi.repository import Gtk, Gdk

MONTHS = 'Enero Febrero Marzo Abril Mayo Junio Julio Agosto Septiembre Octubre Noviembre Diciembre'.split()

def build(panel, button):
    panel.set_orientation(Gtk.Orientation.VERTICAL)
    today = date.today()
    selected = today
    header = Gtk.Box(spacing=6)
    panel.add(header)
    heading = Gtk.Label(xalign=0, hexpand=True, name='month')
    header.add(heading)
    button(header,'go-previous','Mes anterior',lambda:move(-1))
    button(header,'go-next','Mes siguiente',lambda:move(1))
    grid = Gtk.Grid(column_homogeneous=True, row_homogeneous=True, column_spacing=5, row_spacing=2)
    panel.add(grid)
    for col,day in enumerate('L M X J V S D'.split()):
        grid.attach(Gtk.Label(label=day,name='weekday'),col,0,1,1)
    footer = Gtk.Box()
    panel.add(footer)
    summary = Gtk.Label(xalign=0,hexpand=True,name='chosen')
    footer.add(summary)
    reset = Gtk.Button(label='Hoy',name='reset')
    reset.connect('clicked',lambda *_:select(date.today()))
    footer.add(reset)
    def move(delta):
        year,m = divmod(selected.year*12+selected.month-1+delta,12)
        if 1<=year<=9999:
            select(date(year,m+1,min(selected.day,calendar.monthrange(year,m+1)[1])))
    def select(value):
        nonlocal selected
        selected = value
        heading.set_text(f'{MONTHS[value.month-1]} {value.year}')
        summary.set_text(value.strftime('%d / %m / %Y'))
        for item in grid.get_children():
            if isinstance(item,Gtk.Button): item.destroy()
        for i,num in enumerate(calendar.Calendar().itermonthdays(value.year,value.month)):
            if not num: continue
            day = value.replace(day=num)
            b = Gtk.Button(label=str(num),name='selected' if day==selected else 'today' if day==date.today() else 'day')
            b.connect('clicked',lambda _,v=day:select(v))
            grid.attach(b,i%7,1+i//7,1,1)
        grid.show_all()
    def scroll(_,e):
        if e.direction in (Gdk.ScrollDirection.UP,Gdk.ScrollDirection.DOWN):
            move(1 if e.direction==Gdk.ScrollDirection.DOWN else -1)
        return True
    panel.get_toplevel().add_events(Gdk.EventMask.SCROLL_MASK)
    panel.get_toplevel().connect('scroll-event',scroll)
    select(today)

use crate::ui::stile;
use iced::advanced::layout;
use iced::advanced::overlay;
use iced::advanced::renderer;
use iced::advanced::widget::{tree, Operation, Tree, Widget};
use iced::advanced::{Clipboard, Layout, Shell};
use iced::event::{self, Event};
use iced::mouse::{self, Interaction};
use iced::widget::{button, column, container, mouse_area, row, text, Space};
use iced::{Alignment, Element, Fill, Length, Padding, Point, Rectangle, Size, Vector};

/// Spessore in pixel delle fasce sensibili lungo i bordi e gli angoli per il ridimensionamento.
pub const SPESSORE_BORDO_RESIZE: f32 = 5.0;

/// Altezza in pixel della barra superiore trascinabile della finestra.
pub const ALTEZZA_BARRA_TITOLO: f32 = 34.0;

/// Porzione minima orizzontale della barra del titolo mantenuta visibile dentro il viewport
/// affinche' la finestra possa uscire liberamente dai bordi restando sempre afferrabile.
const MARGINE_TITOLO_VISIBILE: f32 = 96.0;

/// Identificativo univoco delle finestre flottanti interne dell'applicazione.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinestraId {
    Compilazione,
    Temi,
    AvvisoTema,
}

/// Bordo o angolo attivo durante il ridimensionamento interattivo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BordoResize {
    Nord,
    Sud,
    Est,
    Ovest,
    NordEst,
    NordOvest,
    SudEst,
    SudOvest,
}

/// Messaggi emessi dalle finestre flottanti per assorbimento clic, spostamento e resize.
#[derive(Debug, Clone, Copy)]
pub enum FinestraMessage {
    /// Consuma clic su aree non interattive evitando qualsiasi azione indesiderata.
    AssorbiClick,
    /// Avvia il trascinamento dalla barra del titolo.
    IniziaSpostamento { id: FinestraId, viewport: Size },
    /// Avvia il ridimensionamento da uno degli 8 bordi/angoli.
    IniziaRidimensionamento {
        id: FinestraId,
        bordo: BordoResize,
        viewport: Size,
    },
    /// Aggiorna la posizione del cursore durante un'interazione attiva.
    MuoviCursore(Point),
    /// Conclude lo spostamento o il ridimensionamento in corso.
    TerminaInterazione,
}

#[derive(Debug, Clone, Copy)]
enum OperazioneFinestra {
    Spostamento {
        ancora: Option<Point>,
        pos_iniziale: Point,
    },
    Ridimensionamento {
        bordo: BordoResize,
        ancora: Option<Point>,
        rect_iniziale: Rectangle,
    },
}

/// Stato geometrico e di interazione di una singola finestra flottante.
#[derive(Debug, Clone)]
pub struct StatoFinestra {
    posizione: Option<Point>,
    dimensione: Size,
    dimensione_minima: Size,
    operazione: Option<OperazioneFinestra>,
}

impl StatoFinestra {
    /// Crea una nuova finestra centrata al primo rendering con le dimensioni specificate.
    pub fn nuova(
        larghezza_iniziale: f32,
        altezza_iniziale: f32,
        larghezza_min: f32,
        altezza_min: f32,
    ) -> Self {
        let min_w = larghezza_min.max(1.0);
        let min_h = altezza_min.max(1.0);
        let init_w = larghezza_iniziale.max(min_w);
        let init_h = altezza_iniziale.max(min_h);
        Self {
            posizione: None,
            dimensione: Size::new(init_w, init_h),
            dimensione_minima: Size::new(min_w, min_h),
            operazione: None,
        }
    }

    /// Indica se la finestra e' attualmente trascinata o ridimensionata.
    pub fn in_interazione(&self) -> bool {
        self.operazione.is_some()
    }

    /// Indica se e' in corso una pura traslazione (dimensione invariata).
    pub fn in_spostamento(&self) -> bool {
        matches!(self.operazione, Some(OperazioneFinestra::Spostamento { .. }))
    }

    /// Restituisce il rettangolo effettivo senza mai ridimensionare automaticamente la finestra
    /// contro i bordi del `viewport`, consentendo la fuoriuscita parziale da sinistra, destra e basso.
    pub fn rettangolo_effettivo(&self, viewport: Size) -> Rectangle {
        let vp_w = if viewport.width.is_finite() && viewport.width > 1.0 {
            viewport.width
        } else {
            1.0
        };
        let vp_h = if viewport.height.is_finite() && viewport.height > 1.0 {
            viewport.height
        } else {
            1.0
        };

        let min_w = self.dimensione_minima.width.max(1.0);
        let min_h = self.dimensione_minima.height.max(1.0);

        let w = self.dimensione.width.max(min_w);
        let h = self.dimensione.height.max(min_h);

        let (x, y) = match self.posizione {
            None => (((vp_w - w) * 0.5).max(0.0), ((vp_h - h) * 0.5).max(0.0)),
            Some(pos) => {
                let margine_x = w.min(MARGINE_TITOLO_VISIBILE);
                let min_x = -(w - margine_x);
                let max_x = (vp_w - margine_x).max(min_x);
                let min_y = 0.0;
                let max_y = (vp_h - ALTEZZA_BARRA_TITOLO).max(0.0);
                (pos.x.clamp(min_x, max_x), pos.y.clamp(min_y, max_y))
            }
        };

        Rectangle {
            x,
            y,
            width: w,
            height: h,
        }
    }

    /// Aggiorna lo stato geometrico in risposta a un `FinestraMessage`.
    pub fn update(&mut self, msg: FinestraMessage, viewport: Size) {
        match msg {
            FinestraMessage::AssorbiClick => {}
            FinestraMessage::IniziaSpostamento { viewport: vp, .. } => {
                let vp_eff = if vp.width > 1.0 && vp.height > 1.0 {
                    vp
                } else {
                    viewport
                };
                let rect = self.rettangolo_effettivo(vp_eff);
                self.posizione = Some(rect.position());
                self.dimensione = rect.size();
                self.operazione = Some(OperazioneFinestra::Spostamento {
                    ancora: None,
                    pos_iniziale: rect.position(),
                });
            }
            FinestraMessage::IniziaRidimensionamento {
                bordo,
                viewport: vp,
                ..
            } => {
                let vp_eff = if vp.width > 1.0 && vp.height > 1.0 {
                    vp
                } else {
                    viewport
                };
                let rect = self.rettangolo_effettivo(vp_eff);
                self.posizione = Some(rect.position());
                self.dimensione = rect.size();
                self.operazione = Some(OperazioneFinestra::Ridimensionamento {
                    bordo,
                    ancora: None,
                    rect_iniziale: rect,
                });
            }
            FinestraMessage::MuoviCursore(punto) => {
                if !punto.x.is_finite() || !punto.y.is_finite() {
                    return;
                }
                let Some(op) = self.operazione else {
                    return;
                };

                match op {
                    OperazioneFinestra::Spostamento {
                        ancora: None,
                        pos_iniziale,
                    } => {
                        self.operazione = Some(OperazioneFinestra::Spostamento {
                            ancora: Some(punto),
                            pos_iniziale,
                        });
                    }
                    OperazioneFinestra::Spostamento {
                        ancora: Some(start),
                        pos_iniziale,
                    } => {
                        let dx = punto.x - start.x;
                        let dy = punto.y - start.y;
                        self.posizione = Some(Point::new(pos_iniziale.x + dx, pos_iniziale.y + dy));
                        let clamped = self.rettangolo_effettivo(viewport);
                        self.posizione = Some(clamped.position());
                    }
                    OperazioneFinestra::Ridimensionamento {
                        bordo,
                        ancora: None,
                        rect_iniziale,
                    } => {
                        self.operazione = Some(OperazioneFinestra::Ridimensionamento {
                            bordo,
                            ancora: Some(punto),
                            rect_iniziale,
                        });
                    }
                    OperazioneFinestra::Ridimensionamento {
                        bordo,
                        ancora: Some(start),
                        rect_iniziale,
                    } => {
                        let dx = punto.x - start.x;
                        let dy = punto.y - start.y;
                        self.applica_resize(bordo, rect_iniziale, dx, dy, viewport);
                    }
                }
            }
            FinestraMessage::TerminaInterazione => {
                self.operazione = None;
            }
        }
    }

    fn applica_resize(
        &mut self,
        bordo: BordoResize,
        iniziale: Rectangle,
        dx: f32,
        dy: f32,
        viewport: Size,
    ) {
        let vp_w = if viewport.width.is_finite() && viewport.width > 1.0 {
            viewport.width
        } else {
            1.0
        };

        let min_w = self.dimensione_minima.width.max(1.0);
        let min_h = self.dimensione_minima.height.max(1.0);
        let margine_x = min_w.min(MARGINE_TITOLO_VISIBILE);

        let mut left = iniziale.x;
        let mut right = iniziale.x + iniziale.width;
        let mut top = iniziale.y;
        let mut bottom = iniziale.y + iniziale.height;

        match bordo {
            BordoResize::Ovest | BordoResize::NordOvest | BordoResize::SudOvest => {
                left = (left + dx).min((right - min_w).min(vp_w - margine_x));
            }
            BordoResize::Est | BordoResize::NordEst | BordoResize::SudEst => {
                right = (right + dx).max((left + min_w).max(margine_x));
            }
            BordoResize::Nord | BordoResize::Sud => {}
        }

        match bordo {
            BordoResize::Nord | BordoResize::NordEst | BordoResize::NordOvest => {
                top = (top + dy).clamp(0.0, (bottom - min_h).max(0.0));
            }
            BordoResize::Sud | BordoResize::SudEst | BordoResize::SudOvest => {
                bottom = (bottom + dy).max(top + min_h);
            }
            BordoResize::Est | BordoResize::Ovest => {}
        }

        self.posizione = Some(Point::new(left, top));
        self.dimensione = Size::new((right - left).max(min_w), (bottom - top).max(min_h));
    }
}

#[derive(Debug, Clone, Default)]
struct StatoLayoutCache {
    dimensione_calcolata: Size,
    nodo_figlio: Option<layout::Node>,
}

/// Contenitore a posizionamento assoluto che assegna al figlio le sue dimensioni esatte
/// indipendentemente dai bordi del viewport (evitando auto-resizing) e isola il re-layout
/// durante il trascinamento puro.
struct PosizionamentoAssoluto<'a, Message, Theme, Renderer> {
    contenuto: Element<'a, Message, Theme, Renderer>,
    rettangolo: Rectangle,
    solo_traslazione: bool,
}

impl<'a, Message, Theme, Renderer> PosizionamentoAssoluto<'a, Message, Theme, Renderer> {
    fn new(
        contenuto: impl Into<Element<'a, Message, Theme, Renderer>>,
        rettangolo: Rectangle,
        solo_traslazione: bool,
    ) -> Self {
        Self {
            contenuto: contenuto.into(),
            rettangolo,
            solo_traslazione,
        }
    }
}

impl<'a, Message, Theme, Renderer> Widget<Message, Theme, Renderer>
    for PosizionamentoAssoluto<'a, Message, Theme, Renderer>
where
    Renderer: iced::advanced::Renderer,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<StatoLayoutCache>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(StatoLayoutCache::default())
    }

    fn size(&self) -> Size<Length> {
        Size {
            width: Length::Fill,
            height: Length::Fill,
        }
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let max_size = limits.max();
        let target_size = Size::new(self.rettangolo.width, self.rettangolo.height);
        let cache = tree.state.downcast_mut::<StatoLayoutCache>();

        if self.solo_traslazione && cache.dimensione_calcolata == target_size {
            if let Some(mut nodo) = cache.nodo_figlio.clone() {
                nodo.move_to_mut(Point::new(self.rettangolo.x, self.rettangolo.y));
                return layout::Node::with_children(max_size, vec![nodo]);
            }
        }

        let child_limits = layout::Limits::new(
            Size::ZERO,
            Size::new(f32::INFINITY, f32::INFINITY),
        )
        .width(self.rettangolo.width)
        .height(self.rettangolo.height);

        let mut nodo =
            self.contenuto
                .as_widget()
                .layout(&mut tree.children[0], renderer, &child_limits);

        cache.dimensione_calcolata = target_size;
        cache.nodo_figlio = Some(nodo.clone());

        nodo.move_to_mut(Point::new(self.rettangolo.x, self.rettangolo.y));
        layout::Node::with_children(max_size, vec![nodo])
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let child_layout = layout.children().next().unwrap();
        let clipped_viewport = bounds
            .intersection(viewport)
            .unwrap_or_else(|| Rectangle::with_size(Size::ZERO));

        renderer.with_layer(bounds, |renderer| {
            self.contenuto.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                child_layout,
                cursor,
                &clipped_viewport,
            );
        });
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.contenuto)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.contenuto));
    }

    fn operate(
        &self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let child_layout = layout.children().next().unwrap();
        self.contenuto.as_widget().operate(
            &mut tree.children[0],
            child_layout,
            renderer,
            operation,
        );
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> event::Status {
        let bounds = layout.bounds();
        let child_layout = layout.children().next().unwrap();
        let child_bounds = child_layout.bounds();

        if matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_)))
            && !cursor.is_over(child_bounds)
        {
            return event::Status::Ignored;
        }

        let clipped_viewport = bounds
            .intersection(viewport)
            .unwrap_or_else(|| Rectangle::with_size(Size::ZERO));

        self.contenuto.as_widget_mut().on_event(
            &mut tree.children[0],
            event,
            child_layout,
            cursor,
            renderer,
            clipboard,
            shell,
            &clipped_viewport,
        )
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> Interaction {
        let bounds = layout.bounds();
        let child_layout = layout.children().next().unwrap();
        let clipped_viewport = bounds
            .intersection(viewport)
            .unwrap_or_else(|| Rectangle::with_size(Size::ZERO));

        self.contenuto.as_widget().mouse_interaction(
            &tree.children[0],
            child_layout,
            cursor,
            &clipped_viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let child_layout = layout.children().next().unwrap();
        self.contenuto.as_widget_mut().overlay(
            &mut tree.children[0],
            child_layout,
            renderer,
            translation,
        )
    }
}

impl<'a, Message, Theme, Renderer> From<PosizionamentoAssoluto<'a, Message, Theme, Renderer>>
    for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: iced::advanced::Renderer + 'a,
{
    fn from(widget: PosizionamentoAssoluto<'a, Message, Theme, Renderer>) -> Self {
        Element::new(widget)
    }
}

fn cursore_bordo(bordo: BordoResize) -> Interaction {
    match bordo {
        BordoResize::Nord | BordoResize::Sud => Interaction::ResizingVertically,
        BordoResize::Est | BordoResize::Ovest => Interaction::ResizingHorizontally,
        BordoResize::NordEst | BordoResize::SudOvest => Interaction::ResizingDiagonallyUp,
        BordoResize::NordOvest | BordoResize::SudEst => Interaction::ResizingDiagonallyDown,
    }
}

fn maniglia_resize<'a, M: Clone + 'a>(
    id: FinestraId,
    bordo: BordoResize,
    viewport: Size,
    larghezza: Length,
    altezza: Length,
    on_finestra: impl Fn(FinestraMessage) -> M + 'a,
) -> Element<'a, M> {
    mouse_area(Space::new(larghezza, altezza))
        .on_press(on_finestra(FinestraMessage::IniziaRidimensionamento {
            id,
            bordo,
            viewport,
        }))
        .interaction(cursore_bordo(bordo))
        .into()
}

/// Avvolge `contenuto` in una finestra flottante trascinabile e ridimensionabile
/// posizionata in modo assoluto sul viewport senza ridimensionamento automatico ai bordi.
pub fn finestra_flottante<'a, M: Clone + 'a>(
    id: FinestraId,
    titolo: &'a str,
    stato: &'a StatoFinestra,
    viewport: Size,
    on_close: M,
    on_finestra: impl Fn(FinestraMessage) -> M + Copy + 'a,
    contenuto: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    let rect = stato.rettangolo_effettivo(viewport);
    let b = Length::Fixed(SPESSORE_BORDO_RESIZE);

    let area_titolo = mouse_area(
        container(text(titolo).size(14).color(stile::TESTO_CHIARO))
            .padding(Padding::from([0.0, 10.0]))
            .align_y(Alignment::Center)
            .width(Fill)
            .height(Fill),
    )
    .on_press(on_finestra(FinestraMessage::IniziaSpostamento {
        id,
        viewport,
    }))
    .interaction(if stato.in_interazione() {
        Interaction::Grabbing
    } else {
        Interaction::Grab
    });

    let bottone_chiudi = button(text("✕").size(13))
        .padding(Padding::from([3.0, 9.0]))
        .style(stile::bottone_barra)
        .on_press(on_close);

    let barra_titolo = container(
        row![area_titolo, bottone_chiudi]
            .spacing(4)
            .padding(Padding {
                top: 0.0,
                right: 6.0,
                bottom: 0.0,
                left: 0.0,
            })
            .align_y(Alignment::Center)
            .width(Fill)
            .height(Fill),
    )
    .width(Fill)
    .height(Length::Fixed(ALTEZZA_BARRA_TITOLO))
    .style(stile::barra_titolo_finestra);

    let corpo = container(contenuto).width(Fill).height(Fill);

    let interno = column![barra_titolo, corpo]
        .spacing(0)
        .width(Fill)
        .height(Fill);

    let riga_superiore = row![
        maniglia_resize(id, BordoResize::NordOvest, viewport, b, b, on_finestra),
        maniglia_resize(id, BordoResize::Nord, viewport, Fill, b, on_finestra),
        maniglia_resize(id, BordoResize::NordEst, viewport, b, b, on_finestra),
    ]
    .spacing(0)
    .width(Fill)
    .height(b);

    let riga_centrale = row![
        maniglia_resize(id, BordoResize::Ovest, viewport, b, Fill, on_finestra),
        interno,
        maniglia_resize(id, BordoResize::Est, viewport, b, Fill, on_finestra),
    ]
    .spacing(0)
    .width(Fill)
    .height(Fill);

    let riga_inferiore = row![
        maniglia_resize(id, BordoResize::SudOvest, viewport, b, b, on_finestra),
        maniglia_resize(id, BordoResize::Sud, viewport, Fill, b, on_finestra),
        maniglia_resize(id, BordoResize::SudEst, viewport, b, b, on_finestra),
    ]
    .spacing(0)
    .width(Fill)
    .height(b);

    let griglia = column![riga_superiore, riga_centrale, riga_inferiore]
        .spacing(0)
        .width(Fill)
        .height(Fill);

    let riquadro = mouse_area(
        container(griglia)
            .width(Length::Fixed(rect.width))
            .height(Length::Fixed(rect.height))
            .style(stile::cornice_finestra_flottante),
    )
    .on_press(on_finestra(FinestraMessage::AssorbiClick));

    PosizionamentoAssoluto::new(riquadro, rect, stato.in_spostamento()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centratura_iniziale_senza_auto_resize_su_viewport_piccolo() {
        let viewport = Size::new(1280.0, 800.0);
        let stato = StatoFinestra::nuova(600.0, 400.0, 300.0, 200.0);
        let rect = stato.rettangolo_effettivo(viewport);
        assert_eq!(rect.x, 340.0);
        assert_eq!(rect.y, 200.0);
        assert_eq!(rect.width, 600.0);
        assert_eq!(rect.height, 400.0);

        // Se il viewport diventa piu' piccolo della finestra, le dimensioni restano intatte
        let rect_piccolo = stato.rettangolo_effettivo(Size::new(500.0, 300.0));
        assert_eq!(rect_piccolo.width, 600.0);
        assert_eq!(rect_piccolo.height, 400.0);
    }

    #[test]
    fn spostamento_esce_dai_bordi_mantenendo_titlebar_afferrabile() {
        let viewport = Size::new(1000.0, 700.0);
        let mut stato = StatoFinestra::nuova(400.0, 300.0, 200.0, 150.0);

        stato.update(
            FinestraMessage::IniziaSpostamento {
                id: FinestraId::Temi,
                viewport,
            },
            viewport,
        );
        assert!(stato.in_interazione());
        assert!(stato.in_spostamento());

        // Primo movimento fissa l'ancora senza salti
        stato.update(
            FinestraMessage::MuoviCursore(Point::new(500.0, 220.0)),
            viewport,
        );
        assert_eq!(
            stato.rettangolo_effettivo(viewport).position(),
            Point::new(300.0, 200.0)
        );

        // Spostamento oltre il bordo destro e inferiore: la finestra esce mantenendo 96px visibili
        stato.update(
            FinestraMessage::MuoviCursore(Point::new(2000.0, 2000.0)),
            viewport,
        );
        let rect = stato.rettangolo_effettivo(viewport);
        assert_eq!(rect.x, 1000.0 - MARGINE_TITOLO_VISIBILE);
        assert_eq!(rect.y, 700.0 - ALTEZZA_BARRA_TITOLO);
        assert_eq!(rect.width, 400.0);
        assert_eq!(rect.height, 300.0);

        // Spostamento oltre il bordo sinistro: x diventa negativo lasciando 96px di titlebar a destra
        stato.update(
            FinestraMessage::MuoviCursore(Point::new(-500.0, -500.0)),
            viewport,
        );
        let rect = stato.rettangolo_effettivo(viewport);
        assert_eq!(rect.x, -(400.0 - MARGINE_TITOLO_VISIBILE));
        assert_eq!(rect.y, 0.0);
        assert_eq!(rect.width, 400.0);
        assert_eq!(rect.height, 300.0);

        stato.update(FinestraMessage::TerminaInterazione, viewport);
        assert!(!stato.in_interazione());
    }

    #[test]
    fn ridimensionamento_otto_direzioni_e_dimensioni_minime() {
        let viewport = Size::new(1200.0, 900.0);
        let mut stato = StatoFinestra::nuova(600.0, 400.0, 300.0, 200.0);

        // Angolo NordOvest: espansione verso alto-sinistra
        stato.update(
            FinestraMessage::IniziaRidimensionamento {
                id: FinestraId::Compilazione,
                bordo: BordoResize::NordOvest,
                viewport,
            },
            viewport,
        );
        stato.update(
            FinestraMessage::MuoviCursore(Point::new(300.0, 250.0)),
            viewport,
        );
        stato.update(
            FinestraMessage::MuoviCursore(Point::new(200.0, 150.0)),
            viewport,
        );
        let r = stato.rettangolo_effettivo(viewport);
        assert_eq!(
            r,
            Rectangle::new(Point::new(200.0, 150.0), Size::new(700.0, 500.0))
        );
        stato.update(FinestraMessage::TerminaInterazione, viewport);

        // Angolo SudEst: riduzione oltre il minimo viene bloccata a (300, 200)
        stato.update(
            FinestraMessage::IniziaRidimensionamento {
                id: FinestraId::Compilazione,
                bordo: BordoResize::SudEst,
                viewport,
            },
            viewport,
        );
        stato.update(
            FinestraMessage::MuoviCursore(Point::new(900.0, 650.0)),
            viewport,
        );
        stato.update(
            FinestraMessage::MuoviCursore(Point::new(250.0, 180.0)),
            viewport,
        );
        let r = stato.rettangolo_effettivo(viewport);
        assert_eq!(
            r,
            Rectangle::new(Point::new(200.0, 150.0), Size::new(300.0, 200.0))
        );
        stato.update(FinestraMessage::TerminaInterazione, viewport);

        // Bordi singoli: Nord, Sud, Est, Ovest, NordEst, SudOvest
        for (bordo, dx, dy, attesa) in [
            (
                BordoResize::Est,
                100.0,
                0.0,
                Rectangle::new(Point::new(200.0, 150.0), Size::new(400.0, 200.0)),
            ),
            (
                BordoResize::Sud,
                0.0,
                150.0,
                Rectangle::new(Point::new(200.0, 150.0), Size::new(400.0, 350.0)),
            ),
            (
                BordoResize::Ovest,
                -50.0,
                0.0,
                Rectangle::new(Point::new(150.0, 150.0), Size::new(450.0, 350.0)),
            ),
            (
                BordoResize::Nord,
                0.0,
                -50.0,
                Rectangle::new(Point::new(150.0, 100.0), Size::new(450.0, 400.0)),
            ),
            (
                BordoResize::NordEst,
                50.0,
                50.0,
                Rectangle::new(Point::new(150.0, 150.0), Size::new(500.0, 350.0)),
            ),
            (
                BordoResize::SudOvest,
                50.0,
                -50.0,
                Rectangle::new(Point::new(200.0, 150.0), Size::new(450.0, 300.0)),
            ),
        ] {
            stato.update(
                FinestraMessage::IniziaRidimensionamento {
                    id: FinestraId::Compilazione,
                    bordo,
                    viewport,
                },
                viewport,
            );
            stato.update(
                FinestraMessage::MuoviCursore(Point::new(400.0, 300.0)),
                viewport,
            );
            stato.update(
                FinestraMessage::MuoviCursore(Point::new(400.0 + dx, 300.0 + dy)),
                viewport,
            );
            assert_eq!(
                stato.rettangolo_effettivo(viewport),
                attesa,
                "fallito {:?}",
                bordo
            );
            stato.update(FinestraMessage::TerminaInterazione, viewport);
        }
    }
}
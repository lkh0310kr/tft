use super::*;

impl tft_shared_ui::component::inline_field::Host for WebWorkspace {
    fn editing(&mut self) -> Option<&mut tft_shared_ui::component::inline_field::Editing> {
        self.title_editing
            .editing
            .as_mut()
            .map(|edit| &mut edit.editing)
    }

    fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_title(window, cx);
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_title(window, cx);
    }
}

tft_shared_ui::impl_inline_field_input_handler!(WebWorkspace);

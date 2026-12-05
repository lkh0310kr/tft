//! Type-erased host services. Feature-specific contracts live in their plugin
//! crates; this module only stores and retrieves opaque service types.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::ops::Deref;
use std::sync::Arc;

use crate::PaneKind;

/// A typed service handle carried through the generic host contract.
pub struct Capability<T: ?Sized + Send + Sync + 'static>(pub Arc<T>);

impl<T: ?Sized + Send + Sync + 'static> Clone for Capability<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: ?Sized + Send + Sync + 'static> Deref for Capability<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Clone, Default)]
struct Services(HashMap<TypeId, Arc<dyn Any + Send + Sync>>);

impl Services {
    fn provide<T: ?Sized + Send + Sync + 'static>(&mut self, service: Arc<T>) {
        self.0
            .insert(TypeId::of::<Capability<T>>(), Arc::new(Capability(service)));
    }

    fn get<T: ?Sized + Send + Sync + 'static>(&self) -> Option<Arc<Capability<T>>> {
        self.0
            .get(&TypeId::of::<Capability<T>>())
            .cloned()?
            .downcast::<Capability<T>>()
            .ok()
    }
}

/// Generic, feature-agnostic services supplied to a pane by its host.
#[derive(Default)]
pub struct PaneServices {
    by_pane: HashMap<PaneKind, Services>,
    active: Services,
}

impl PaneServices {
    pub fn provide<T: ?Sized + Send + Sync + 'static>(&mut self, kind: PaneKind, service: Arc<T>) {
        self.by_pane.entry(kind).or_default().provide(service);
    }

    pub fn for_pane(&self, kind: PaneKind) -> Self {
        Self {
            by_pane: HashMap::new(),
            active: self.by_pane.get(&kind).cloned().unwrap_or_default(),
        }
    }

    pub fn get<T: ?Sized + Send + Sync + 'static>(&self) -> Option<Arc<Capability<T>>> {
        self.active.get()
    }
}
